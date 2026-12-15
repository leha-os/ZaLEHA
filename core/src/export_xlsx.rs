//! Excel (.xlsx) export of one account's address book, groups, group members, CRM roster
//! and (optionally) recent text messages. The "Danh bạ" / "Thành viên nhóm" / "Khách hàng"
//! sheets use the same headers the CRM importer reads (Họ tên, SĐT, Ngày sinh, Nhóm, Ghi chú),
//! so the file can be imported into another Zalo account to rebuild the contact list.

use crate::session::Session;
use anyhow::Result;
use rust_xlsxwriter::{Color, Format, FormatAlign, FormatBorder, Workbook, Worksheet};
use serde_json::{json, Value};
use std::path::Path;

const HEADER_FILL: u32 = 0xBBDEFB;
const TITLE_COLOR: u32 = 0x0D47A1;
const MAX_MESSAGES: usize = 100_000;

pub(crate) struct Styles {
    company: Format,
    title: Format,
    note: Format,
    header: Format,
    first: Format,
    cell: Format,
    total: Format,
}

pub(crate) fn styles() -> Styles {
    let base = || Format::new().set_font_name("Arial");
    let bordered = || base().set_font_size(11).set_border(FormatBorder::Thin).set_align(FormatAlign::VerticalCenter);
    Styles {
        company: base().set_font_size(14).set_bold().set_font_color(Color::RGB(TITLE_COLOR)),
        title: base().set_font_size(16).set_bold().set_font_color(Color::RGB(TITLE_COLOR)),
        note: base().set_font_size(10).set_italic(),
        header: bordered().set_bold().set_background_color(Color::RGB(HEADER_FILL)).set_align(FormatAlign::Center).set_text_wrap(),
        first: bordered().set_align(FormatAlign::Left),
        cell: bordered().set_align(FormatAlign::Center),
        total: bordered().set_bold().set_background_color(Color::RGB(HEADER_FILL)).set_align(FormatAlign::Center),
    }
}

/// DD/MM/YYYY HH:mm in the device time zone.
fn dt(ms: i64) -> String {
    if ms <= 0 {
        return String::new();
    }
    crate::crm::local(ms).format("%d/%m/%Y %H:%M").to_string()
}

fn bday(raw: &str) -> String {
    crate::crm::people::normalize_birthday(raw).unwrap_or_else(|| raw.trim().to_string())
}

/// Writes the title block, header row, data rows and a total row.
/// `rows[i][0]` is left-aligned, the rest centered (text, so phones keep their leading 0).
pub(crate) fn sheet(ws: &mut Worksheet, st: &Styles, company: &str, report: &str, note: &str, heads: &[(&str, f64)], rows: &[Vec<String>]) -> Result<()> {
    let last = (heads.len() as u16).saturating_sub(1);
    ws.merge_range(0, 0, 0, last, company, &st.company)?;
    ws.merge_range(1, 0, 1, last, report, &st.title)?;
    ws.merge_range(2, 0, 2, last, &format!("Ngày xuất: {}", dt(crate::util::now_ms())), &st.note)?;
    ws.merge_range(3, 0, 3, last, note, &st.note)?;
    ws.set_row_height(1, 24)?;
    let h = 5u32;
    ws.set_row_height(h, 30)?;
    for (c, (name, w)) in heads.iter().enumerate() {
        ws.write_string_with_format(h, c as u16, *name, &st.header)?;
        ws.set_column_width(c as u16, *w)?;
    }
    // STT column first, then the data: column 0 (STT) centered, column 1 (name) left.
    for (i, r) in rows.iter().enumerate() {
        let row = h + 1 + i as u32;
        for (c, v) in r.iter().enumerate() {
            let f = if c == 1 { &st.first } else { &st.cell };
            ws.write_string_with_format(row, c as u16, v, f)?;
        }
    }
    let tr = h + 1 + rows.len() as u32;
    ws.write_string_with_format(tr, 0, "Tổng", &st.total)?;
    ws.merge_range(tr, 1, tr, last.max(1), &format!("{} dòng", rows.len()), &st.total)?;
    ws.set_freeze_panes(h + 1, 0)?;
    if !rows.is_empty() {
        ws.autofilter(h, 0, h + rows.len() as u32, last)?;
    }
    Ok(())
}

pub fn export(s: &Session, dest: &Path, with_messages: bool, label: &str) -> Result<Value> {
    let st = styles();
    let company = if label.trim().is_empty() { "ZaLEHA".to_string() } else { format!("ZaLEHA — {}", label.trim()) };
    let restore = "Khôi phục sang Zalo khác: đăng nhập tài khoản mới → CRM → Khách hàng → Nhập Excel (chọn file này) → Khớp Zalo → Kết bạn.";

    // 1. Contacts
    let contacts: Vec<(String, String, String, String, i64)> = s.db.with_db(|c| {
        let mut q = c.prepare("SELECT id, name, phone, COALESCE(birthday,''), is_friend FROM contacts ORDER BY is_friend DESC, name COLLATE NOCASE")?;
        let v = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?.filter_map(|r| r.ok()).collect();
        Ok(v)
    })?;
    let rows: Vec<Vec<String>> = contacts
        .iter()
        .enumerate()
        .map(|(i, (id, name, phone, bd, friend))| {
            vec![
                (i + 1).to_string(),
                name.clone(),
                phone.clone(),
                bday(bd),
                if *friend != 0 { "Bạn bè".into() } else { "Người lạ".into() },
                if phone.is_empty() { "Không có SĐT (người này ẩn số)".into() } else { String::new() },
                id.clone(),
            ]
        })
        .collect();
    let with_phone = contacts.iter().filter(|c| !c.2.is_empty()).count();
    let mut wb = Workbook::new();
    let heads = [("STT", 7.0), ("Họ tên", 30.0), ("SĐT", 16.0), ("Ngày sinh", 13.0), ("Nhóm", 12.0), ("Ghi chú", 30.0), ("Zalo ID", 22.0)];
    sheet(wb.add_worksheet().set_name("1. Danh bạ")?, &st, &company, "DANH BẠ ZALO", restore, &heads, &rows)?;

    // 2. Groups (+ 3. members)
    let groups: Vec<(String, String, String, i64)> = s.db.with_db(|c| {
        let mut q = c.prepare("SELECT id, title, COALESCE(members,'[]'), last_ts FROM conversations WHERE kind=1 AND is_deleted=0 ORDER BY title COLLATE NOCASE")?;
        let v = q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.filter_map(|r| r.ok()).collect();
        Ok(v)
    })?;
    let mut grows = Vec::new();
    let mut mrows = Vec::new();
    for (i, (id, title, members, last)) in groups.iter().enumerate() {
        let n = serde_json::from_str::<Vec<Value>>(members).map(|l| l.len()).unwrap_or(0);
        grows.push(vec![(i + 1).to_string(), title.clone(), n.to_string(), dt(*last), id.trim_start_matches("g_").to_string()]);
        for m in s.db.conv_members(id) {
            let st_ = |k: &str| m[k].as_str().unwrap_or("").to_string();
            mrows.push(vec![(mrows.len() + 1).to_string(), st_("name"), st_("phone"), bday(&st_("birthday")), title.clone(), st_("id")]);
        }
    }
    let gheads = [("STT", 7.0), ("Tên", 36.0), ("Số thành viên", 14.0), ("Tin gần nhất", 18.0), ("Mã nhóm", 24.0)];
    sheet(wb.add_worksheet().set_name("2. Nhóm")?, &st, &company, "DANH SÁCH NHÓM", "Mở Zalo trên tài khoản mới và xin link mời vào lại các nhóm này.", &gheads, &grows)?;
    let mheads = [("STT", 7.0), ("Họ tên", 30.0), ("SĐT", 16.0), ("Ngày sinh", 13.0), ("Nhóm", 30.0), ("Zalo ID", 22.0)];
    sheet(wb.add_worksheet().set_name("3. Thành viên nhóm")?, &st, &company, "THÀNH VIÊN NHÓM", "Mở thông tin từng nhóm một lần để app tải danh sách thành viên.", &mheads, &mrows)?;

    // 4. CRM roster
    let people: Vec<Vec<String>> = s.db.with_db(|c| {
        let mut q = c.prepare("SELECT name, phone, birthday, segment, tags, note FROM crm_people WHERE is_deleted=0 ORDER BY name COLLATE NOCASE")?;
        let v = q
            .query_map([], |r| Ok(vec![r.get::<_, String>(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?]))?
            .filter_map(|r| r.ok())
            .collect();
        Ok(v)
    })
    .unwrap_or_default();
    let prows: Vec<Vec<String>> = people.into_iter().enumerate().map(|(i, mut p)| {
        p[2] = bday(&p[2]);
        let mut r = vec![(i + 1).to_string()];
        r.extend(p);
        r
    }).collect();
    let pheads = [("STT", 7.0), ("Họ tên", 30.0), ("SĐT", 16.0), ("Ngày sinh", 13.0), ("Nhóm", 16.0), ("Thẻ", 18.0), ("Ghi chú", 32.0)];
    sheet(wb.add_worksheet().set_name("4. Khách hàng CRM")?, &st, &company, "KHÁCH HÀNG CRM", restore, &pheads, &prows)?;

    // 5. Messages (optional, newest first, text only)
    let mut msg_count = 0usize;
    if with_messages {
        let msgs: Vec<Vec<String>> = s.db.with_db(|c| {
            let mut q = c.prepare(
                "SELECT m.ts, COALESCE(cv.title, m.conv_id), CASE WHEN m.mine=1 THEN 'Tôi' ELSE m.sender_name END,
                        CASE WHEN m.body<>'' THEN m.body ELSE '[Ảnh/tệp/sticker]' END
                 FROM messages m LEFT JOIN conversations cv ON cv.id=m.conv_id
                 WHERE m.is_deleted=0 AND m.recalled=0 ORDER BY m.ts DESC LIMIT ?1",
            )?;
            let v = q
                .query_map([MAX_MESSAGES as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?
                .filter_map(|r| r.ok())
                .enumerate()
                .map(|(i, (ts, conv, who, body))| vec![(i + 1).to_string(), conv, dt(ts), who, body.chars().take(32000).collect()])
                .collect();
            Ok(v)
        })?;
        msg_count = msgs.len();
        let theads = [("STT", 8.0), ("Hội thoại", 28.0), ("Thời gian", 18.0), ("Người gửi", 22.0), ("Nội dung", 60.0)];
        sheet(wb.add_worksheet().set_name("5. Tin nhắn")?, &st, &company, "TIN NHẮN (MỚI NHẤT)", &format!("Tối đa {MAX_MESSAGES} tin gần nhất, chỉ phần chữ."), &theads, &msgs)?;
    }

    wb.save(dest)?;
    Ok(json!({"contacts": contacts.len(), "withPhone": with_phone, "groups": groups.len(), "members": mrows.len(), "customers": prows.len(), "messages": msg_count}))
}
