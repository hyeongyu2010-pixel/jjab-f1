//! 가상의 팀과 선수 (`people.js`).

/// 팀 이름과 색 세 개.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Team {
    pub name: &'static str,
    pub c: [&'static str; 3],
}

/// 얼굴: 피부, 머리모양, 머리색, 눈색, 턱, 코, 광대, 눈썹, 수염.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Face {
    pub skin: u8,
    pub hair: u8,
    pub hc: u8,
    pub eye: u8,
    pub jaw: f64,
    pub nose: f64,
    pub cheek: f64,
    pub brow: f64,
    pub beard: f64,
}

/// 선수. `team`은 [`TEAMS`]의 인덱스.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Driver {
    pub name: &'static str,
    pub no: u32,
    pub team: usize,
    pub face: Face,
}

/// 화면에 쓰는 세 글자 약칭 (`code`).
pub fn code(name: &str) -> String {
    name.chars()
        .filter(|c| !c.is_whitespace())
        .take(3)
        .collect()
}

const fn team(name: &'static str, c: [&'static str; 3]) -> Team {
    Team { name, c }
}

pub const TEAMS: [Team; 11] = [
    team("한결 레이싱", ["#f4f5f7", "#d8291c", "#17191c"]),
    team("보레아스", ["#0f6e7c", "#d9e3e4", "#e8542a"]),
    team("스쿠데리아 로마노", ["#a51220", "#f0e9dd", "#1b1b1d"]),
    team("노르드 모터", ["#1c3f94", "#e9edf2", "#f2b632"]),
    team("킹스턴 GP", ["#0e4d33", "#cfd6cf", "#c9a227"]),
    team("오리가미 스피드", ["#ece8e1", "#23272b", "#e0457b"]),
    team("팔콘 다이내믹스", ["#e8731a", "#1d2124", "#f6f6f4"]),
    team("알타이르", ["#6b7178", "#e9ebec", "#3fae5a"]),
    team("메르카토르", ["#5b2a86", "#e6e0ee", "#f08a24"]),
    team("델마르", ["#3aa0d8", "#f7f7f5", "#163a5c"]),
    team("아이언우드", ["#26282b", "#b98b4e", "#eceae6"]),
];

const fn driver(name: &'static str, no: u32, team: usize, face: Face) -> Driver {
    Driver {
        name,
        no,
        team,
        face,
    }
}

#[allow(clippy::too_many_arguments)]
const fn face(
    skin: u8,
    hair: u8,
    hc: u8,
    eye: u8,
    jaw: f64,
    nose: f64,
    cheek: f64,
    brow: f64,
    beard: f64,
) -> Face {
    Face {
        skin,
        hair,
        hc,
        eye,
        jaw,
        nose,
        cheek,
        brow,
        beard,
    }
}

#[rustfmt::skip]
pub const DRIVERS: [Driver; 22] = [
    driver("윤서진", 27, 0, face(2, 1, 0, 0, 0.4, 0.45, 0.5, 0.5, 0.0)),
    driver("강도윤", 8, 0, face(2, 0, 0, 0, 0.6, 0.5, 0.5, 0.6, 0.0)),
    driver("테오 랑베르", 41, 1, face(0, 2, 2, 2, 0.5, 0.6, 0.4, 0.5, 0.3)),
    driver("미카 라이네", 5, 1, face(0, 1, 4, 3, 0.45, 0.4, 0.6, 0.3, 0.0)),
    driver("파올로 디 산테", 71, 2, face(1, 3, 1, 1, 0.6, 0.7, 0.5, 0.8, 0.6)),
    driver("라파 콘데", 14, 2, face(1, 1, 1, 0, 0.5, 0.6, 0.4, 0.7, 0.4)),
    driver("에밀 노르드", 3, 3, face(0, 0, 3, 3, 0.7, 0.5, 0.5, 0.4, 0.2)),
    driver("요나스 베크", 88, 3, face(0, 2, 2, 2, 0.55, 0.55, 0.4, 0.5, 0.0)),
    driver("올리 해스턴", 62, 4, face(0, 3, 5, 2, 0.5, 0.45, 0.6, 0.5, 0.5)),
    driver("칼럼 리스", 19, 4, face(4, 0, 0, 0, 0.6, 0.6, 0.6, 0.6, 0.2)),
    driver("모리 케이타", 9, 5, face(2, 3, 0, 0, 0.35, 0.4, 0.5, 0.5, 0.0)),
    driver("세키 하루토", 47, 5, face(2, 2, 1, 0, 0.45, 0.45, 0.6, 0.4, 0.0)),
    driver("잭 웰든", 33, 6, face(1, 1, 3, 3, 0.7, 0.5, 0.5, 0.5, 0.4)),
    driver("데숀 파커", 24, 6, face(5, 0, 0, 0, 0.55, 0.7, 0.5, 0.6, 0.3)),
    driver("니코 브란트", 11, 7, face(0, 3, 1, 1, 0.5, 0.6, 0.5, 0.6, 0.2)),
    driver("토마 빌라르", 58, 7, face(1, 2, 1, 1, 0.4, 0.65, 0.4, 0.5, 0.0)),
    driver("산티 오르테가", 77, 8, face(3, 1, 0, 0, 0.6, 0.55, 0.6, 0.7, 0.5)),
    driver("브루노 알메이다", 21, 8, face(3, 3, 1, 1, 0.5, 0.6, 0.5, 0.6, 0.0)),
    driver("다비 로카", 36, 9, face(1, 0, 1, 0, 0.65, 0.6, 0.5, 0.7, 0.6)),
    driver("리엄 포스터", 52, 9, face(0, 2, 3, 2, 0.5, 0.5, 0.5, 0.4, 0.0)),
    driver("아르노 페탱", 17, 10, face(0, 1, 2, 1, 0.45, 0.7, 0.4, 0.5, 0.2)),
    driver("이고르 바신", 66, 10, face(0, 0, 4, 3, 0.7, 0.5, 0.6, 0.4, 0.3)),
];
