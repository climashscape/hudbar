use anyhow::{anyhow, Result};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f64,
    pub g: f64,
    pub b: f64,
    pub a: f64,
}

impl Color {
    pub fn with_alpha(self, opacity: f64) -> Self {
        Self {
            a: (self.a * opacity.clamp(0.0, 1.0)).clamp(0.0, 1.0),
            ..self
        }
    }
}

pub fn parse_color(input: &str) -> Result<Color> {
    let value = input.trim().trim_start_matches('#');
    let parse = |s: &str| -> Result<u8> {
        u8::from_str_radix(s, 16).map_err(|_| anyhow!("invalid hex color component {s:?}"))
    };
    match value.len() {
        6 => Ok(Color {
            r: parse(&value[0..2])? as f64 / 255.0,
            g: parse(&value[2..4])? as f64 / 255.0,
            b: parse(&value[4..6])? as f64 / 255.0,
            a: 1.0,
        }),
        8 => Ok(Color {
            r: parse(&value[0..2])? as f64 / 255.0,
            g: parse(&value[2..4])? as f64 / 255.0,
            b: parse(&value[4..6])? as f64 / 255.0,
            a: parse(&value[6..8])? as f64 / 255.0,
        }),
        _ => Err(anyhow!("color {input:?} must be #RRGGBB or #RRGGBBAA")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_six_digit_color() {
        let color = parse_color("#76B900").unwrap();
        assert!((color.r - 118.0 / 255.0).abs() < 1e-9);
        assert!((color.g - 185.0 / 255.0).abs() < 1e-9);
        assert_eq!(color.a, 1.0);
    }

    #[test]
    fn parses_eight_digit_color() {
        let color = parse_color("#00000080").unwrap();
        assert!((color.a - 128.0 / 255.0).abs() < 1e-9);
    }

    #[test]
    fn rejects_bad_color() {
        assert!(parse_color("#12345").is_err());
        assert!(parse_color("nope").is_err());
    }
}
