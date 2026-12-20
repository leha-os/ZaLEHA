//! Đọc tối đa 256 KiB đầu ảnh, theo image_size.py; ảnh hỏng trả (0,0).
const JPEG_INSPECT_MAX_BYTES: usize = 2 * 1024 * 1024;

fn be16(b:&[u8],at:usize)->Option<u16>{let end=at.checked_add(2)?;Some(u16::from_be_bytes(b.get(at..end)?.try_into().ok()?))}
fn le16(b:&[u8],at:usize)->Option<u16>{let end=at.checked_add(2)?;Some(u16::from_le_bytes(b.get(at..end)?.try_into().ok()?))}
fn le32(b:&[u8],at:usize)->Option<u32>{let end=at.checked_add(4)?;Some(u32::from_le_bytes(b.get(at..end)?.try_into().ok()?))}
fn be32(b:&[u8],at:usize)->Option<u32>{let end=at.checked_add(4)?;Some(u32::from_be_bytes(b.get(at..end)?.try_into().ok()?))}
fn orientation(t:&[u8])->Option<u16>{
    let little=match t.get(..2)?{b"II"=>true,b"MM"=>false,_=>return None};
    let magic=if little{le16(t,2)?}else{be16(t,2)?};
    if magic!=0x002a{return None;}
    let off=if little{le32(t,4)?}else{be32(t,4)?} as usize;
    let count=if little{le16(t,off)?}else{be16(t,off)?};
    for i in 0..count as usize{
        let p=off.checked_add(2)?.checked_add(12_usize.checked_mul(i)?)?;
        let tag=if little{le16(t,p)?}else{be16(t,p)?};
        if tag==0x0112{
            let val_at=p.checked_add(8)?;
            let val=if little{le16(t,val_at)?}else{be16(t,val_at)?};
            return Some(if (1_u16..=8_u16).contains(&val){val}else{1_u16});
        }
    }
    Some(1_u16)
}
pub fn format(b:&[u8])->Option<&'static str>{
    if b.starts_with(b"\xff\xd8\xff"){Some("jpg")}else if b.starts_with(b"\x89PNG\r\n\x1a\n"){Some("png")}
    else if b.starts_with(b"GIF8"){Some("gif")}else if b.starts_with(b"RIFF")&&b.get(8..12)==Some(b"WEBP"){Some("webp")}
    else if b.starts_with(b"BM"){Some("bmp")}else{None}
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JpegMeta {
    pub raw_width: u32,
    pub raw_height: u32,
    pub display_width: u32,
    pub display_height: u32,
    pub orientation: u16,
    pub sof_marker: u8,
    pub precision: u8,
    pub components: u8,
    pub is_yuv420: bool,
    pub has_icc_profile: bool,
    pub adobe_transform: Option<u8>,
}

impl JpegMeta {
    pub fn is_timeline_safe_baseline(&self) -> bool {
        self.raw_width > 0
            && self.raw_height > 0
            && self.orientation == 1
            && self.sof_marker == 0xc0
            && self.precision == 8
            && self.components == 3
            && self.is_yuv420
            && !self.has_icc_profile
            && !matches!(self.adobe_transform, Some(0 | 2))
    }
}

pub fn inspect_jpeg(b: &[u8]) -> Option<JpegMeta> {
    let b = &b[..b.len().min(JPEG_INSPECT_MAX_BYTES)];
    if !b.starts_with(b"\xff\xd8") {
        return None;
    }
    let mut at: usize = 2;
    let mut orient: u16 = 1;
    let mut has_icc_profile = false;
    let mut adobe_transform: Option<u8> = None;
    while at + 4 <= b.len() {
        if b[at] != 0xff {
            at += 1;
            continue;
        }
        let marker = b[at + 1];
        if marker == 0xff {
            at += 1;
            continue;
        }
        if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            at += 2;
            continue;
        }
        if marker == 0xda {
            break;
        }
        let length = be16(b, at + 2)? as usize;
        if length < 2 {
            return None;
        }
        let seg_end = at.checked_add(2)?.checked_add(length)?;
        if marker == 0xe1 && b.get(at + 4..at + 10) == Some(b"Exif\0\0") {
            orient = b
                .get(at + 10..seg_end)
                .and_then(orientation)
                .filter(|&o| (1_u16..=8_u16).contains(&o))
                .unwrap_or(1_u16);
        } else if marker == 0xe2 && b.get(at + 4..at + 16) == Some(b"ICC_PROFILE\0") {
            has_icc_profile = true;
        } else if marker == 0xee && length >= 14 && b.get(at + 4..at + 9) == Some(b"Adobe") {
            adobe_transform = b.get(at + 15).copied();
        } else if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            let precision = *b.get(at + 4)?;
            let raw_height = be16(b, at + 5)? as u32;
            let raw_width = be16(b, at + 7)? as u32;
            let components = *b.get(at + 9)?;
            if raw_width == 0 || raw_height == 0 {
                return None;
            }
            let is_yuv420 = components == 3
                && length >= 17
                && !matches!(
                    (b.get(at + 10), b.get(at + 13), b.get(at + 16)),
                    (Some(&b'R'), Some(&b'G'), Some(&b'B'))
                )
                && b.get(at + 11) == Some(&0x22)
                && b.get(at + 14) == Some(&0x11)
                && b.get(at + 17) == Some(&0x11);
            let (display_width, display_height) = if (5_u16..=8_u16).contains(&orient) {
                (raw_height, raw_width)
            } else {
                (raw_width, raw_height)
            };
            return Some(JpegMeta {
                raw_width,
                raw_height,
                display_width,
                display_height,
                orientation: orient,
                sof_marker: marker,
                precision,
                components,
                is_yuv420,
                has_icc_profile,
                adobe_transform,
            });
        }
        at = seg_end;
    }
    None
}

fn reset_tiff_orientation(t: &mut [u8]) -> Option<bool> {
    let little = match t.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let magic = if little { le16(t, 2)? } else { be16(t, 2)? };
    if magic != 0x002a {
        return None;
    }
    let off = if little { le32(t, 4)? } else { be32(t, 4)? } as usize;
    let count = if little { le16(t, off)? } else { be16(t, off)? } as usize;
    let mut changed = false;
    for i in 0..count {
        let Some(p) = off
            .checked_add(2)
            .and_then(|v| 12_usize.checked_mul(i).and_then(|d| v.checked_add(d)))
        else {
            break;
        };
        let Some(tag) = (if little { le16(t, p) } else { be16(t, p) }) else {
            break;
        };
        if tag == 0x0112 {
            let Some(typ_at) = p.checked_add(2) else {
                break;
            };
            let Some(typ) = (if little { le16(t, typ_at) } else { be16(t, typ_at) }) else {
                break;
            };
            let Some(cnt_at) = p.checked_add(4) else {
                break;
            };
            let Some(val_count) = (if little { le32(t, cnt_at) } else { be32(t, cnt_at) }) else {
                break;
            };
            if typ != 3 || val_count != 1 {
                continue;
            }
            let Some(val_at) = p.checked_add(8) else {
                break;
            };
            let Some(val_end) = val_at.checked_add(2) else {
                break;
            };
            if val_end > t.len() {
                break;
            }
            let Some(old_val) = (if little { le16(t, val_at) } else { be16(t, val_at) }) else {
                break;
            };
            if old_val != 1_u16 {
                let bytes = if little {
                    1_u16.to_le_bytes()
                } else {
                    1_u16.to_be_bytes()
                };
                t[val_at..val_end].copy_from_slice(&bytes);
                changed = true;
            }
        }
    }
    Some(changed)
}

pub fn reset_jpeg_exif_orientation(b: &mut [u8]) -> bool {
    if !b.starts_with(b"\xff\xd8") {
        return false;
    }
    let limit = b.len().min(JPEG_INSPECT_MAX_BYTES);
    let mut at: usize = 2;
    let mut changed = false;
    while at + 4 <= limit {
        if b[at] != 0xff {
            at += 1;
            continue;
        }
        let marker = b[at + 1];
        if marker == 0xff {
            at += 1;
            continue;
        }
        if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            at += 2;
            continue;
        }
        if marker == 0xda {
            break;
        }
        let Some(len_u16) = be16(&b[..limit], at + 2) else {
            break;
        };
        let length = len_u16 as usize;
        if length < 2 {
            break;
        }
        let Some(seg_end) = at.checked_add(2).and_then(|v| v.checked_add(length)) else {
            break;
        };
        if marker == 0xe1 && b[..limit].get(at + 4..at + 10) == Some(b"Exif\0\0") {
            let tiff_start = at + 10;
            let tiff_end = seg_end.min(b.len());
            if tiff_start < tiff_end
                && reset_tiff_orientation(&mut b[tiff_start..tiff_end]) == Some(true)
            {
                changed = true;
            }
        }
        at = seg_end;
    }
    changed
}

pub fn strip_jpeg_app_metadata(b: &[u8]) -> Option<Vec<u8>> {
    if !b.starts_with(b"\xff\xd8") {
        return None;
    }
    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    out.extend_from_slice(b"\xff\xd8");
    let mut at: usize = 2;
    while at + 2 <= b.len() {
        if b[at] != 0xff {
            return None;
        }
        let marker = b[at + 1];
        if marker == 0xff {
            at += 1;
            continue;
        }
        if marker == 0xd8 || marker == 0x01 || (0xd0..=0xd7).contains(&marker) {
            out.extend_from_slice(&b[at..at + 2]);
            at += 2;
            continue;
        }
        if marker == 0xda {
            out.extend_from_slice(&b[at..]);
            return Some(out);
        }
        let length = be16(b, at + 2)? as usize;
        if length < 2 {
            return None;
        }
        let seg_end = at.checked_add(2)?.checked_add(length)?;
        if seg_end > b.len() {
            return None;
        }
        if marker != 0xe1 && marker != 0xe2 {
            out.extend_from_slice(&b[at..seg_end]);
        }
        at = seg_end;
    }
    None
}

fn measured(b:&[u8])->Option<(u32,u32)>{
    if b.starts_with(b"\xff\xd8"){
        let meta = inspect_jpeg(b)?;
        Some((meta.display_width, meta.display_height))
    }else if b.starts_with(b"\x89PNG\r\n\x1a\n"){Some((be32(b,16)?,be32(b,20)?))}
    else if b.starts_with(b"GIF87a")||b.starts_with(b"GIF89a"){Some((le16(b,6)? as u32,le16(b,8)? as u32))}
    else if b.starts_with(b"RIFF")&&b.get(8..12)==Some(b"WEBP"){
        match b.get(12..16)?{
            b"VP8 "=>Some(((le16(b,26)?&0x3fff) as u32,(le16(b,28)?&0x3fff) as u32)),
            b"VP8L"=>{let v=le32(b,21)?;Some(((v&0x3fff)+1,((v>>14)&0x3fff)+1))},
            b"VP8X"=>{let w=b.get(24..27)?;let h=b.get(27..30)?;Some((u32::from_le_bytes([w[0],w[1],w[2],0])+1,u32::from_le_bytes([h[0],h[1],h[2],0])+1))},_=>None,
        }
    }else{None}
}
pub fn image_size(b:&[u8])->(u32,u32){measured(&b[..b.len().min(262144)]).filter(|(w,h)|*w>0&&*h>0).unwrap_or((0,0))}

#[cfg(test)]
mod tests{
    use super::*;

    fn make_sof(marker: u8, width: u16, height: u16, comps: &[(u8, u8, u8)]) -> Vec<u8> {
        let length: u16 = 8_u16 + (3_u16 * comps.len() as u16);
        let mut seg: Vec<u8> = Vec::with_capacity(2 + length as usize);
        seg.extend_from_slice(&[0xff, marker]);
        seg.extend_from_slice(&length.to_be_bytes());
        seg.push(8_u8);
        seg.extend_from_slice(&height.to_be_bytes());
        seg.extend_from_slice(&width.to_be_bytes());
        seg.push(comps.len() as u8);
        for &(id, samp, qid) in comps {
            seg.extend_from_slice(&[id, samp, qid]);
        }
        seg
    }

    fn make_exif_app1(little: bool, orient: u16) -> Vec<u8> {
        let mut tiff: Vec<u8> = Vec::with_capacity(26);
        if little {
            tiff.extend_from_slice(b"II");
            tiff.extend_from_slice(&0x002a_u16.to_le_bytes());
            tiff.extend_from_slice(&8_u32.to_le_bytes());
            tiff.extend_from_slice(&1_u16.to_le_bytes());
            tiff.extend_from_slice(&0x0112_u16.to_le_bytes());
            tiff.extend_from_slice(&3_u16.to_le_bytes());
            tiff.extend_from_slice(&1_u32.to_le_bytes());
            tiff.extend_from_slice(&orient.to_le_bytes());
            tiff.extend_from_slice(&[0_u8, 0_u8]);
            tiff.extend_from_slice(&0_u32.to_le_bytes());
        } else {
            tiff.extend_from_slice(b"MM");
            tiff.extend_from_slice(&0x002a_u16.to_be_bytes());
            tiff.extend_from_slice(&8_u32.to_be_bytes());
            tiff.extend_from_slice(&1_u16.to_be_bytes());
            tiff.extend_from_slice(&0x0112_u16.to_be_bytes());
            tiff.extend_from_slice(&3_u16.to_be_bytes());
            tiff.extend_from_slice(&1_u32.to_be_bytes());
            tiff.extend_from_slice(&orient.to_be_bytes());
            tiff.extend_from_slice(&[0_u8, 0_u8]);
            tiff.extend_from_slice(&0_u32.to_be_bytes());
        }
        let length: u16 = (2 + 6 + tiff.len()) as u16;
        let mut seg: Vec<u8> = Vec::with_capacity(2 + length as usize);
        seg.extend_from_slice(&[0xff, 0xe1]);
        seg.extend_from_slice(&length.to_be_bytes());
        seg.extend_from_slice(b"Exif\0\0");
        seg.extend_from_slice(&tiff);
        seg
    }

    fn make_icc_app2() -> Vec<u8> {
        let payload = b"ICC_PROFILE\0\x01\x01\xaa\xbb";
        let length: u16 = (2 + payload.len()) as u16;
        let mut seg: Vec<u8> = Vec::with_capacity(2 + length as usize);
        seg.extend_from_slice(&[0xff, 0xe2]);
        seg.extend_from_slice(&length.to_be_bytes());
        seg.extend_from_slice(payload);
        seg
    }

    fn make_adobe_app14(transform: u8) -> Vec<u8> {
        let mut seg: Vec<u8> = Vec::with_capacity(16);
        seg.extend_from_slice(&[0xff, 0xee]);
        seg.extend_from_slice(&14_u16.to_be_bytes());
        seg.extend_from_slice(b"Adobe");
        seg.extend_from_slice(&[0_u8, 100_u8, 0_u8, 0_u8, 0_u8, 0_u8, transform]);
        seg
    }

    fn wrap_jpeg(segments: &[&[u8]]) -> Vec<u8> {
        let mut out: Vec<u8> = vec![0xff, 0xd8];
        for seg in segments {
            out.extend_from_slice(seg);
        }
        out.extend_from_slice(&[0xff, 0xda, 0x00, 0x04, 0x00, 0x00, 0x11, 0x22, 0xff, 0xd9]);
        out
    }

    #[test]
    fn png_jpeg_exif_webp_and_truncations(){
        let mut png=b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();png.extend(640_u32.to_be_bytes());png.extend(360_u32.to_be_bytes());assert_eq!(image_size(&png),(640,360));
        let mut jpeg=b"\xff\xd8\xff\xe1\0\x22Exif\0\0II\x2a\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        jpeg.extend(b"\xff\xc0\0\x0b\x08\x01\x68\x02\x80\x01\x01\x11\0");assert_eq!(image_size(&jpeg),(360,640));
        let mut webp=b"RIFF\0\0\0\0WEBPVP8X\0\0\0\0\0\0\0\0".to_vec();webp.extend([0x7f,2,0,0x67,1,0]);assert_eq!(image_size(&webp),(640,360));
        for data in [&png,&jpeg,&webp]{for n in 0..data.len(){let _=image_size(&data[..n]);}}
        assert_eq!(image_size(b"not an image"),(0,0));
    }

    #[test]
    fn malformed_exif_max_u32_offset_does_not_overflow() {
        for endian in [b"II".as_slice(), b"MM".as_slice()] {
            let mut jpeg = b"\xff\xd8\xff\xe1\0\x10Exif\0\0".to_vec();
            jpeg.extend_from_slice(endian);
            jpeg.extend_from_slice(&[0x00, 0x2a]);
            jpeg.extend_from_slice(&[0xff, 0xff, 0xff, 0xff]);
            jpeg.extend_from_slice(b"\xff\xc0\0\x0b\x08\x01\x68\x02\x80\x01\x01\x11\0");
            assert_eq!(image_size(&jpeg), (640, 360));
        }
    }

    #[test]
    fn inspect_jpeg_classifies_baseline_exif_sof_subsampling_icc_and_adobe() {
        let sof_420 = make_sof(0xc0, 1179, 2556, &[(1, 0x22, 0), (2, 0x11, 1), (3, 0x11, 1)]);
        let baseline = wrap_jpeg(&[&sof_420]);
        let meta = inspect_jpeg(&baseline).expect("baseline jpeg");
        assert_eq!(
            meta,
            JpegMeta {
                raw_width: 1179,
                raw_height: 2556,
                display_width: 1179,
                display_height: 2556,
                orientation: 1,
                sof_marker: 0xc0,
                precision: 8,
                components: 3,
                is_yuv420: true,
                has_icc_profile: false,
                adobe_transform: None,
            }
        );
        assert!(meta.is_timeline_safe_baseline());

        let exif6 = make_exif_app1(true, 6);
        let sof_landscape = make_sof(0xc0, 2556, 1179, &[(1, 0x22, 0), (2, 0x11, 1), (3, 0x11, 1)]);
        let rotated = wrap_jpeg(&[&exif6, &sof_landscape]);
        let meta = inspect_jpeg(&rotated).expect("exif6 jpeg");
        assert_eq!(meta.raw_width, 2556);
        assert_eq!(meta.raw_height, 1179);
        assert_eq!(meta.display_width, 1179);
        assert_eq!(meta.display_height, 2556);
        assert_eq!(meta.orientation, 6);
        assert!(!meta.is_timeline_safe_baseline());
        assert_eq!(image_size(&rotated), (1179, 2556));

        let exif9 = make_exif_app1(false, 9);
        let out_of_range = wrap_jpeg(&[&exif9, &sof_420]);
        let meta = inspect_jpeg(&out_of_range).expect("exif9 jpeg");
        assert_eq!(meta.orientation, 1);
        assert!(meta.is_timeline_safe_baseline());

        let sof_prog = make_sof(0xc2, 640, 480, &[(1, 0x22, 0), (2, 0x11, 1), (3, 0x11, 1)]);
        let meta = inspect_jpeg(&wrap_jpeg(&[&sof_prog])).expect("progressive jpeg");
        assert_eq!(meta.sof_marker, 0xc2);
        assert!(!meta.is_timeline_safe_baseline());

        let sof_444 = make_sof(0xc0, 333, 555, &[(1, 0x11, 0), (2, 0x11, 1), (3, 0x11, 1)]);
        let meta = inspect_jpeg(&wrap_jpeg(&[&sof_444])).expect("yuv444 jpeg");
        assert!(!meta.is_yuv420);
        assert!(!meta.is_timeline_safe_baseline());

        let sof_rgb = make_sof(
            0xc0,
            333,
            555,
            &[(b'R', 0x22, 0), (b'G', 0x11, 1), (b'B', 0x11, 1)],
        );
        let meta = inspect_jpeg(&wrap_jpeg(&[&sof_rgb])).expect("rgb jpeg");
        assert!(!meta.is_yuv420);
        assert!(!meta.is_timeline_safe_baseline());

        let sof_cmyk = make_sof(
            0xc0,
            640,
            480,
            &[(1, 0x22, 0), (2, 0x11, 1), (3, 0x11, 1), (4, 0x22, 0)],
        );
        let meta = inspect_jpeg(&wrap_jpeg(&[&sof_cmyk])).expect("cmyk jpeg");
        assert_eq!(meta.components, 4);
        assert!(!meta.is_yuv420);
        assert!(!meta.is_timeline_safe_baseline());

        let icc = make_icc_app2();
        let meta = inspect_jpeg(&wrap_jpeg(&[&icc, &sof_420])).expect("icc jpeg");
        assert!(meta.has_icc_profile);
        assert!(!meta.is_timeline_safe_baseline());

        let adobe0 = make_adobe_app14(0);
        let meta = inspect_jpeg(&wrap_jpeg(&[&adobe0, &sof_420])).expect("adobe0 jpeg");
        assert_eq!(meta.adobe_transform, Some(0));
        assert!(!meta.is_timeline_safe_baseline());

        let adobe2 = make_adobe_app14(2);
        let meta = inspect_jpeg(&wrap_jpeg(&[&adobe2, &sof_420])).expect("adobe2 jpeg");
        assert_eq!(meta.adobe_transform, Some(2));
        assert!(!meta.is_timeline_safe_baseline());

        let adobe1 = make_adobe_app14(1);
        let meta = inspect_jpeg(&wrap_jpeg(&[&adobe1, &sof_420])).expect("adobe1 jpeg");
        assert_eq!(meta.adobe_transform, Some(1));
        assert!(meta.is_timeline_safe_baseline());
    }

    #[test]
    fn reset_jpeg_exif_orientation_handles_le_be_and_malformed_offsets() {
        let sof = make_sof(0xc0, 2556, 1179, &[(1, 0x22, 0), (2, 0x11, 1), (3, 0x11, 1)]);
        for (little, orient) in [(true, 6_u16), (false, 8_u16)] {
            let exif = make_exif_app1(little, orient);
            let mut jpeg = wrap_jpeg(&[&exif, &sof]);
            assert_eq!(inspect_jpeg(&jpeg).expect("meta before").orientation, orient);
            assert!(reset_jpeg_exif_orientation(&mut jpeg));
            let after = inspect_jpeg(&jpeg).expect("meta after");
            assert_eq!(after.orientation, 1);
            assert_eq!((after.display_width, after.display_height), (2556, 1179));
            assert!(!reset_jpeg_exif_orientation(&mut jpeg));
        }

        for (endian, magic) in [
            (b"II".as_slice(), [0x2a_u8, 0x00_u8]),
            (b"MM".as_slice(), [0x00_u8, 0x2a_u8]),
        ] {
            let mut jpeg = b"\xff\xd8\xff\xe1\0\x10Exif\0\0".to_vec();
            jpeg.extend_from_slice(endian);
            jpeg.extend_from_slice(&magic);
            jpeg.extend_from_slice(&[0xff_u8, 0xff_u8, 0xff_u8, 0xff_u8]);
            jpeg.extend_from_slice(&sof);
            assert!(!reset_jpeg_exif_orientation(&mut jpeg));
        }
    }

    #[test]
    fn strip_jpeg_app_metadata_removes_app1_app2_keeps_sof_and_sos_and_survives_truncation() {
        let app0 = b"\xff\xe0\x00\x10JFIF\0\x01\x02\0\0\x01\0\x01\0\0";
        let exif = make_exif_app1(true, 6);
        let icc = make_icc_app2();
        let dqt = b"\xff\xdb\x00\x04\x00\x01";
        let sof = make_sof(0xc0, 640, 480, &[(1, 0x22, 0), (2, 0x11, 1), (3, 0x11, 1)]);
        let jpeg = wrap_jpeg(&[app0, &exif, &icc, dqt, &sof]);

        let stripped = strip_jpeg_app_metadata(&jpeg).expect("stripped jpeg");
        assert!(!stripped.windows(6).any(|w| w == b"Exif\0\0"));
        assert!(!stripped.windows(12).any(|w| w == b"ICC_PROFILE\0"));
        assert!(stripped.windows(5).any(|w| w == b"JFIF\0"));
        assert!(stripped.windows(dqt.len()).any(|w| w == dqt));
        assert!(stripped.ends_with(&[0xff, 0xda, 0x00, 0x04, 0x00, 0x00, 0x11, 0x22, 0xff, 0xd9]));

        let meta = inspect_jpeg(&stripped).expect("stripped meta");
        assert!(meta.is_timeline_safe_baseline());
        assert_eq!((meta.raw_width, meta.raw_height), (640, 480));
        assert_eq!(meta.orientation, 1);
        assert!(!meta.has_icc_profile);

        for n in 0..jpeg.len() {
            let res = strip_jpeg_app_metadata(&jpeg[..n]);
            if n < jpeg.len() - 8 {
                assert!(res.is_none(), "expected None for truncated prefix length {n}");
            }
        }
    }
}
