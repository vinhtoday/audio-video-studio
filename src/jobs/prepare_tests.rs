//! Test kế hoạch chia phần: mở rộng job con, tiến độ/cancel theo phần,
//! giới hạn chia và độ dài từng phần.


use super::*;

use std::collections::HashMap;

use crate::split::{Span};

// -----------------------------------------------------------------
// B2: chia phần — mở rộng job con, khoá phần, tên file.
// -----------------------------------------------------------------

#[tokio::test]
async fn expand_children_moi_phan_mot_job_con() {
    let store = JobStore::new();
    let job = job_with_children();
    let id = job.id;
    store.insert(job).await;

    let mut plans: HashMap<String, Vec<Span>> = HashMap::new();
    plans.insert("fb".into(), vec![(0.0, 8.333), (8.333, 16.667), (16.667, 25.0)]);
    store.expand_children(&id, &plans).await;

    let st = store.get_status(&id).await.unwrap();
    assert_eq!(st.total_count, 5, "3 preset, 1 preset chia 3 → 5 job con");
    let keys: Vec<&str> = st.children.iter().map(|c| c.key.as_str()).collect();
    assert_eq!(keys, vec!["tiktok", "fb.phan1", "fb.phan2", "fb.phan3", "yt"]);
    let p2 = st.children.iter().find(|c| c.key == "fb.phan2").unwrap();
    assert_eq!(p2.preset_id, "fb", "preset THẬT giữ nguyên để lưu kho/zip");
    assert_eq!(p2.label, "fb — Phần 2/3");
    let part = p2.part.unwrap();
    assert_eq!((part.index, part.total, part.start, part.end), (2, 3, 8.333, 16.667));
    assert!(st.children[0].part.is_none(), "preset không chia không có part");
    assert_eq!(store.child_keys(&id).await, keys.iter().map(|k| k.to_string()).collect::<Vec<_>>());
}

#[test]
fn needs_split_theo_gioi_han_va_audio_only() {
    assert!(needs_split(&target("reels", Some(90)), 500.0, 90.0));
    assert!(!needs_split(&target("reels", Some(90)), 90.0, 90.0), "vừa giới hạn không chia");
    assert!(!needs_split(&target("tiktok", Some(0)), 500.0, 0.0), "0 = không giới hạn");
    assert!(!needs_split(&target("tiktok", None), 500.0, 0.0));
    assert!(!needs_split(&target("audio_only", Some(60)), 500.0, 60.0), "MP3 không chia");
    // K1: vượt không quá 0.5s (dung sai) → không chia; hơn 0.5s → chia.
    assert!(!needs_split(&target("reels", Some(90)), 90.4, 90.0), "vượt 0.4s vẫn trong dung sai");
    assert!(!needs_split(&target("reels", Some(90)), 90.5, 90.0), "đúng giới hạn + 0.5s");
    assert!(needs_split(&target("reels", Some(90)), 90.6, 90.0), "vượt 0.6s thì chia");
}

#[test]
fn parts_for_mot_phan_khi_khong_chia() {
    let plans: HashMap<String, Vec<Span>> = HashMap::new();
    let one = parts_for(&target("fb", Some(90)), &plans);
    assert_eq!((one.len(), one[0].key.as_str(), one[0].part.is_none()), (1, "fb", true));
    let mut plans = plans;
    plans.insert("fb".into(), vec![(0.0, 3.0), (3.0, 6.0)]);
    let two = parts_for(&target("fb", Some(90)), &plans);
    assert_eq!(two.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), vec!["fb.phan1", "fb.phan2"]);
    assert_eq!(two[1].part.unwrap().index, 2);
}

#[test]
fn part_out_duration_theo_phan_hoac_gioi_han() {
    let max = Some(60u64);
    // Không chia: min(audio, giới hạn).
    assert_eq!(part_out_duration(None, 25.0, max), 25.0);
    assert_eq!(part_out_duration(None, 150.0, max), 60.0);
    assert_eq!(part_out_duration(None, 150.0, Some(0)), 150.0, "0 = không giới hạn");
    // Có phần: đúng độ dài phần, bất kể giới hạn.
    let p = ChildPart { index: 2, total: 3, start: 60.0, end: 110.0 };
    assert_eq!(part_out_duration(Some(&p), 150.0, max), 50.0);
}
