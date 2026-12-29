//! The 32 teams by ESPN's team id (stable; the URLs and the phone's settings use it): the short code shown on the
//! watch. 31 and 32 are not used by ESPN.

const CODES: [&str; 35] = [
    "", "ATL", "BUF", "CHI", "CIN", "CLE", "DAL", "DEN", "DET", "GB", "TEN", "IND", "KC", "LV", "LAR", "MIA", "MIN",
    "NE", "NO", "NYG", "NYJ", "PHI", "ARI", "PIT", "LAC", "SF", "SEA", "TB", "WSH", "CAR", "JAX", "", "", "BAL", "HOU",
];

/// Chicago, the default until the phone says otherwise.
pub const DEFAULT: u8 = 3;

pub fn code(id: u8) -> &'static str {
    CODES.get(usize::from(id)).copied().filter(|c| !c.is_empty()).unwrap_or("OPP")
}

pub fn valid(id: u8) -> bool {
    !code(id).eq("OPP")
}

/// A team id as the phone stores it ("3"), or `None`.
pub fn parse(v: &[u8]) -> Option<u8> {
    let s = core::str::from_utf8(v).ok()?.trim();
    let id: u8 = s.parse().ok()?;
    valid(id).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes() {
        assert_eq!(code(3), "CHI");
        assert_eq!(code(9), "GB");
        assert_eq!(code(34), "HOU");
        assert_eq!(code(31), "OPP");
        assert_eq!(code(200), "OPP");
        assert_eq!(parse(b"3"), Some(3));
        assert_eq!(parse(b" 33 "), Some(33));
        assert_eq!(parse(b"32"), None);
        assert_eq!(parse(b"x"), None);
        assert_eq!((1..=34).filter(|&i| valid(i)).count(), 32);
    }
}
