use cliamp_plugin::Value;

// Cell tiers, low to high. A cell shows the highest one drawn into it, 0 is
// a cell without dots.
pub const DIM: u8 = 1;
pub const TEXT: u8 = 2;
pub const BEAT: u8 = 3;
pub const HOT: u8 = 4;

pub const RESET: &str = "\x1b[0m";

// The [plugins.wormhole] section of config.toml. cliamp hands over strings.
pub struct Config(Value);

impl From<Value> for Config {
    fn from(value: Value) -> Config {
        Config(value)
    }
}

impl Config {
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0[key].as_str()
    }
}

// The escape sequence that starts each tier, indexed by tier.
pub struct Colors([String; 5]);

impl Colors {
    // The defaults are the terminal's own gray, white, yellow and red.
    pub fn new(config: &Config) -> Colors {
        Colors([
            String::new(),
            sgr(config.get("dim"), 7),
            sgr(config.get("text"), 15),
            sgr(config.get("beat"), 11),
            sgr(config.get("hot"), 9),
        ])
    }

    pub fn tier(&self, tier: u8) -> &str {
        &self.0[tier as usize]
    }
}

// A color is a palette index (0-255) or "#rrggbb", and the # may be left
// out. Only the leading part counts, so a "# comment" behind the value does
// no harm. Anything else gets the fallback.
pub fn sgr(value: Option<&str>, fallback: u32) -> String {
    let value = value.unwrap_or_default().trim_ascii_start();
    let digits = value.strip_prefix('#').unwrap_or(value);
    let hex = digits.as_bytes();
    if hex.len() >= 6
        && hex[..6].iter().all(u8::is_ascii_hexdigit)
        && hex.get(6).is_none_or(|c| !c.is_ascii_hexdigit())
    {
        let part = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).unwrap();
        return format!("\x1b[38;2;{};{};{}m", part(0), part(2), part(4));
    }
    // An index ends at anything but a hex digit: "12a" is neither.
    let end = value
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(value.len());
    let ends = value[end..]
        .chars()
        .next()
        .is_none_or(|c| !c.is_ascii_hexdigit());
    // A number too long for u32 is still a number, just past 255.
    let n = match &value[..end] {
        n if !n.is_empty() && ends => n.parse().unwrap_or(u32::MAX),
        _ => fallback,
    };
    match n {
        0..8 => format!("\x1b[{}m", 30 + n),
        8..16 => format!("\x1b[{}m", 82 + n),
        _ => format!("\x1b[38;5;{}m", n.min(255)),
    }
}

#[cfg(test)]
mod tests {
    use super::sgr;

    #[test]
    fn colors() {
        for (value, fallback, want) in [
            (None, 7, "\x1b[37m"),
            (Some("8"), 7, "\x1b[90m"),
            (Some("15"), 7, "\x1b[97m"),
            (Some("0"), 7, "\x1b[30m"),
            (Some("200"), 7, "\x1b[38;5;200m"),
            (Some(" 244  # gray"), 7, "\x1b[38;5;244m"),
            (Some("#102030"), 7, "\x1b[38;2;16;32;48m"),
            (Some("102030"), 7, "\x1b[38;2;16;32;48m"),
            (Some("#A0b0C0 # x"), 7, "\x1b[38;2;160;176;192m"),
            (Some("70000"), 7, "\x1b[38;5;255m"),
            (Some("99999999999"), 7, "\x1b[38;5;255m"),
            (Some("abc"), 7, "\x1b[37m"),
            (Some("#12"), 15, "\x1b[97m"),
            (Some("-5"), 11, "\x1b[93m"),
            (Some(""), 9, "\x1b[91m"),
            (Some("7\x1b]0;x\x07"), 9, "\x1b[37m"),
            (Some("#ffffff\x1b[2J"), 9, "\x1b[38;2;255;255;255m"),
            // Seven hex digits are no color, but the leading digits are a number.
            (Some("1234567"), 9, "\x1b[38;5;255m"),
            (Some("12a"), 9, "\x1b[91m"),
        ] {
            assert_eq!(sgr(value, fallback), want, "{value:?}");
        }
    }
}
