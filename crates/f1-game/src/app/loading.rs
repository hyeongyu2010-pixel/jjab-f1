//! The loading screen's stage names (`setTrack`, `Scenery.build`, `start`).

/// What the upload to the screen is doing at `done` (0..=1) of the way.
pub(super) fn stage(done: f32) -> &'static str {
    const STAGES: [&str; 10] = [
        "노면 텍스처",
        "노면과 연석",
        "지형",
        "방호벽",
        "관중석",
        "피트와 시설물",
        "숲",
        "원경",
        "차량 배치",
        "선수 입장",
    ];
    let i = (done.clamp(0.0, 1.0) * STAGES.len() as f32) as usize;
    STAGES[i.min(STAGES.len() - 1)]
}
