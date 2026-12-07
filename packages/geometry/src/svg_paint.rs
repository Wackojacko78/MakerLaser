//! Effective SVG paint for import.
//!
//! The SVG importer turns every drawn shape into its outline, whichever way it was painted.
//! This module keeps the colour that outline came from so the artwork can stay grouped by
//! source colour after import: the inherited `fill`, `stroke`, `color`, `stroke-width`,
//! opacity and `visibility` properties are resolved the way SVG resolves them (presentation
//! attributes, then the `style` attribute), and each colour is normalised to `#RRGGBB`.
//!
//! What is deliberately not here: CSS selectors and `<style>` rules (roxmltree is an XML
//! parser, not a browser), gradient and pattern paints (`url(#...)` is kept only through its
//! fallback colour), markers, and the rendering difference between a stroke and a fill. Both
//! become the same outline; both colours are recorded on it.

use makerlaser_common::PathPaint;

/// The paint properties inherited down the SVG tree. Values are raw CSS text, exactly as
/// written, so they can be resolved once the whole style is known.
#[derive(Debug, Clone, PartialEq)]
pub struct PaintStyle {
    pub fill: String,
    pub stroke: String,
    /// The `color` property, which `currentColor` refers to.
    pub color: String,
    pub stroke_width: f64,
    pub opacity: f64,
    pub fill_opacity: f64,
    pub stroke_opacity: f64,
    /// `visibility`: false after `hidden` or `collapse` (it is inherited, unlike `display`).
    pub visible: bool,
}

impl Default for PaintStyle {
    fn default() -> Self {
        // SVG's initial values: a black fill, no stroke, stroke-width 1, everything visible.
        PaintStyle {
            fill: "black".to_string(),
            stroke: "none".to_string(),
            color: "black".to_string(),
            stroke_width: 1.0,
            opacity: 1.0,
            fill_opacity: 1.0,
            stroke_opacity: 1.0,
            visible: true,
        }
    }
}

impl PaintStyle {
    /// Applies one property (`fill`, `stroke`, `color`, `stroke-width`, `opacity`,
    /// `fill-opacity`, `stroke-opacity` or `visibility`). Unknown properties are ignored;
    /// `inherit` and `unset` keep the inherited value, which is already in `self`.
    pub fn apply(&mut self, name: &str, value: &str) {
        let value = value.trim();
        if value.is_empty() {
            return;
        }
        let lower = value.to_ascii_lowercase();
        if lower == "inherit" || lower == "unset" {
            return;
        }
        match name {
            "fill" => self.fill = value.to_string(),
            "stroke" => self.stroke = value.to_string(),
            "color" => self.color = value.to_string(),
            "stroke-width" => {
                self.stroke_width = number_with_optional_unit(value).unwrap_or(self.stroke_width)
            }
            "opacity" => self.opacity = opacity_value(value).unwrap_or(self.opacity),
            "fill-opacity" => self.fill_opacity = opacity_value(value).unwrap_or(self.fill_opacity),
            "stroke-opacity" => {
                self.stroke_opacity = opacity_value(value).unwrap_or(self.stroke_opacity)
            }
            "visibility" => {
                self.visible = !matches!(lower.as_str(), "hidden" | "collapse");
            }
            _ => {}
        }
    }

    /// Applies a `style="a:b; c:d"` attribute. It wins over presentation attributes, as in CSS.
    pub fn apply_style(&mut self, style: &str) {
        for declaration in style.split(';') {
            let Some((name, value)) = declaration.split_once(':') else {
                continue;
            };
            self.apply(name.trim(), value.trim());
        }
    }

    /// The paint of a shape drawn with this style, or an empty paint when nothing would be
    /// visible (no stroke, no fill, zero width, zero opacity or hidden).
    pub fn effective_paint(&self) -> PathPaint {
        if !self.visible {
            return PathPaint::default();
        }
        let overall = if self.opacity.is_finite() {
            self.opacity.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let fill = if overall > 0.0 && self.fill_opacity > 0.0 {
            resolve_paint(&self.fill, &self.color)
        } else {
            None
        };
        let stroke = if overall > 0.0 && self.stroke_opacity > 0.0 && self.stroke_width > 0.0 {
            resolve_paint(&self.stroke, &self.color)
        } else {
            None
        };
        PathPaint { stroke, fill }
    }
}

fn opacity_value(value: &str) -> Option<f64> {
    let v = value.trim();
    if let Some(percent) = v.strip_suffix('%') {
        return percent.trim().parse::<f64>().ok().map(|p| p / 100.0);
    }
    v.parse::<f64>().ok()
}

/// The leading number of a length, ignoring its unit: only zero and non-zero matter here.
fn number_with_optional_unit(value: &str) -> Option<f64> {
    let value = value.trim();
    let split = value
        .find(|c: char| c.is_ascii_alphabetic() || c == '%')
        .unwrap_or(value.len());
    value[..split].trim().parse::<f64>().ok()
}

/// The effective colour of one paint value: `None` for `none`, `transparent`, an unresolved
/// paint server, or a colour this importer does not understand.
pub fn resolve_paint(value: &str, current_color: &str) -> Option<String> {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if lower.is_empty() || lower == "none" || lower == "transparent" {
        return None;
    }
    if lower == "currentcolor" {
        // Guard against `color: currentColor` looping back on itself.
        return if current_color.eq_ignore_ascii_case("currentcolor") {
            None
        } else {
            resolve_paint(current_color, "black")
        };
    }
    // A paint server (gradient, pattern) cannot be rendered by this importer. Its fallback
    // colour, as in `url(#g) red`, is the best available colour; without one there is none.
    if lower.starts_with("url(") {
        let close = value.find(')')?;
        return resolve_paint(value[close + 1..].trim(), current_color);
    }
    parse_color(value)
}

/// Parses a CSS colour to upper-case `#RRGGBB`. Supports hex (3, 4, 6 and 8 digits), `rgb()`,
/// `rgba()`, `hsl()`, `hsla()` and the common named colours. Alpha is ignored (a fully
/// transparent colour becomes `None`).
pub fn parse_color(value: &str) -> Option<String> {
    let value = value.trim();
    let lower = value.to_ascii_lowercase();
    if lower == "transparent" {
        return None;
    }
    if let Some(hex) = lower.strip_prefix('#') {
        return parse_hex(hex);
    }
    if let Some(rest) = lower
        .strip_prefix("rgb(")
        .or_else(|| lower.strip_prefix("rgba("))
    {
        let parts = function_parts(rest.strip_suffix(')')?);
        let r = channel_value(parts.first()?)?;
        let g = channel_value(parts.get(1)?)?;
        let b = channel_value(parts.get(2)?)?;
        let alpha = parts.get(3).map(|p| alpha_value(p)).unwrap_or(Some(1.0))?;
        if alpha == 0.0 {
            return None;
        }
        return Some(rgb_hex(r, g, b));
    }
    if let Some(rest) = lower
        .strip_prefix("hsl(")
        .or_else(|| lower.strip_prefix("hsla("))
    {
        let parts = function_parts(rest.strip_suffix(')')?);
        let h = parts.first()?.trim_end_matches("deg").parse::<f64>().ok()?;
        let s = percent_value(parts.get(1)?)? / 100.0;
        let l = percent_value(parts.get(2)?)? / 100.0;
        let alpha = parts.get(3).map(|p| alpha_value(p)).unwrap_or(Some(1.0))?;
        if alpha == 0.0 {
            return None;
        }
        let (r, g, b) = hsl_to_rgb(h, s, l);
        return Some(rgb_hex(r, g, b));
    }
    named_color(&lower).map(|(r, g, b)| rgb_hex(r as f64, g as f64, b as f64))
}

fn parse_hex(hex: &str) -> Option<String> {
    let digits: Vec<u8> = hex
        .chars()
        .map(|c| c.to_digit(16).map(|d| d as u8))
        .collect::<Option<_>>()?;
    let (r, g, b, alpha) = match digits.len() {
        3 => (digits[0] * 17, digits[1] * 17, digits[2] * 17, 255),
        4 => (
            digits[0] * 17,
            digits[1] * 17,
            digits[2] * 17,
            digits[3] * 17,
        ),
        6 => (
            digits[0] * 16 + digits[1],
            digits[2] * 16 + digits[3],
            digits[4] * 16 + digits[5],
            255,
        ),
        8 => (
            digits[0] * 16 + digits[1],
            digits[2] * 16 + digits[3],
            digits[4] * 16 + digits[5],
            digits[6] * 16 + digits[7],
        ),
        _ => return None,
    };
    if alpha == 0 {
        return None;
    }
    Some(rgb_hex(r as f64, g as f64, b as f64))
}

/// Splits `rgb()`/`hsl()` arguments on commas, spaces and the `/` of the modern syntax.
fn function_parts(body: &str) -> Vec<&str> {
    body.split(|c: char| c == ',' || c == '/' || c.is_whitespace())
        .filter(|p| !p.is_empty())
        .collect()
}

/// One `rgb()` channel: 0-255, or a percentage of 255.
fn channel_value(part: &str) -> Option<f64> {
    let p = part.trim();
    if let Some(percent) = p.strip_suffix('%') {
        percent.parse::<f64>().ok().map(|v| v / 100.0 * 255.0)
    } else {
        p.parse::<f64>().ok()
    }
}

/// One `hsl()` saturation or lightness: a percentage (or a plain 0-100 number).
fn percent_value(part: &str) -> Option<f64> {
    let p = part.trim().trim_end_matches('%');
    p.parse::<f64>().ok()
}

/// Alpha: 0-1, or a percentage.
fn alpha_value(part: &str) -> Option<f64> {
    let p = part.trim();
    if let Some(percent) = p.strip_suffix('%') {
        percent.parse::<f64>().ok().map(|v| v / 100.0)
    } else {
        p.parse::<f64>().ok()
    }
}

fn rgb_hex(r: f64, g: f64, b: f64) -> String {
    let channel = |v: f64| -> u8 {
        if v.is_finite() {
            v.round().clamp(0.0, 255.0) as u8
        } else {
            0
        }
    };
    format!("#{:02X}{:02X}{:02X}", channel(r), channel(g), channel(b))
}

fn hsl_to_rgb(h: f64, s: f64, l: f64) -> (f64, f64, f64) {
    let hue = h.rem_euclid(360.0) / 360.0;
    let s = s.clamp(0.0, 1.0);
    let l = l.clamp(0.0, 1.0);
    if s == 0.0 {
        return (l * 255.0, l * 255.0, l * 255.0);
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let channel = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        v * 255.0
    };
    (
        channel(hue + 1.0 / 3.0),
        channel(hue),
        channel(hue - 1.0 / 3.0),
    )
}

/// The named colours MakerLaser resolves, as CSS defines them. A name not listed here is kept
/// as no colour rather than guessed at.
fn named_color(name: &str) -> Option<(u8, u8, u8)> {
    let rgb = match name {
        "black" => (0, 0, 0),
        "white" => (255, 255, 255),
        "red" => (255, 0, 0),
        "green" => (0, 128, 0),
        "blue" => (0, 0, 255),
        "yellow" => (255, 255, 0),
        "cyan" | "aqua" => (0, 255, 255),
        "magenta" | "fuchsia" => (255, 0, 255),
        "gray" | "grey" => (128, 128, 128),
        "silver" => (192, 192, 192),
        "maroon" => (128, 0, 0),
        "olive" => (128, 128, 0),
        "lime" => (0, 255, 0),
        "teal" => (0, 128, 128),
        "navy" => (0, 0, 128),
        "purple" => (128, 0, 128),
        "orange" => (255, 165, 0),
        "pink" => (255, 192, 203),
        "brown" => (165, 42, 42),
        "gold" => (255, 215, 0),
        "violet" => (238, 130, 238),
        "indigo" => (75, 0, 130),
        "darkred" => (139, 0, 0),
        "darkgreen" => (0, 100, 0),
        "darkblue" => (0, 0, 139),
        "darkgray" | "darkgrey" => (169, 169, 169),
        "lightgray" | "lightgrey" => (211, 211, 211),
        "whitesmoke" => (245, 245, 245),
        "beige" => (245, 245, 220),
        "khaki" => (240, 230, 140),
        "salmon" => (250, 128, 114),
        "tomato" => (255, 99, 71),
        "coral" => (255, 127, 80),
        "crimson" => (220, 20, 60),
        "darkorange" => (255, 140, 0),
        "chocolate" => (210, 105, 30),
        "sienna" => (160, 82, 45),
        "tan" => (210, 180, 140),
        "wheat" => (245, 222, 179),
        "lavender" => (230, 230, 250),
        "plum" => (221, 160, 221),
        "orchid" => (218, 112, 214),
        "turquoise" => (64, 224, 208),
        "skyblue" => (135, 206, 235),
        "steelblue" => (70, 130, 180),
        "royalblue" => (65, 105, 225),
        "dodgerblue" => (30, 144, 255),
        "slateblue" => (106, 90, 205),
        "midnightblue" => (25, 25, 112),
        "forestgreen" => (34, 139, 34),
        "seagreen" => (46, 139, 87),
        "springgreen" => (0, 255, 127),
        "yellowgreen" => (154, 205, 50),
        "chartreuse" => (127, 255, 0),
        "azure" => (240, 255, 255),
        "aliceblue" => (240, 248, 255),
        "ivory" => (255, 255, 240),
        "linen" => (250, 240, 230),
        "snow" => (255, 250, 250),
        _ => return None,
    };
    Some(rgb)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equivalent_colour_forms_normalise_to_one_hex_value() {
        for text in [
            "#f00",
            "#FF0000",
            "#ff0000",
            "red",
            "rgb(255,0,0)",
            "RGB( 255 , 0 , 0 )",
            "rgb(100%, 0%, 0%)",
            "rgba(255, 0, 0, 0.5)",
            "hsl(0, 100%, 50%)",
            "hsl(0 100% 50%)",
        ] {
            assert_eq!(parse_color(text).as_deref(), Some("#FF0000"), "{text}");
        }
    }

    #[test]
    fn colours_are_clamped_and_rounded_to_bytes() {
        assert_eq!(parse_color("rgb(300,-5,127.6)").as_deref(), Some("#FF0080"));
        assert_eq!(parse_color("#abc").as_deref(), Some("#AABBCC"));
        assert_eq!(parse_color("#abcd").as_deref(), Some("#AABBCC"));
    }

    #[test]
    fn none_transparent_and_fully_transparent_colours_have_no_colour() {
        for text in ["none", "transparent", "#ff000000", "rgba(255,0,0,0)"] {
            assert_eq!(parse_color(text), None, "{text}");
        }
        assert_eq!(resolve_paint("none", "black"), None);
    }

    #[test]
    fn current_colour_and_paint_server_fallbacks_are_resolved() {
        assert_eq!(
            resolve_paint("currentColor", "#00ff00").as_deref(),
            Some("#00FF00")
        );
        assert_eq!(
            resolve_paint("url(#grad) blue", "black").as_deref(),
            Some("#0000FF")
        );
        assert_eq!(resolve_paint("url(#grad)", "black"), None);
        // A broken `color: currentColor` cannot loop forever.
        assert_eq!(resolve_paint("currentColor", "currentColor"), None);
    }

    #[test]
    fn an_unknown_named_colour_is_not_guessed_at() {
        assert_eq!(parse_color("not-a-colour"), None);
        assert_eq!(parse_color("rebeccapurple"), None);
    }

    #[test]
    fn the_default_style_is_a_black_fill_and_no_stroke() {
        let paint = PaintStyle::default().effective_paint();
        assert_eq!(paint.fill.as_deref(), Some("#000000"));
        assert_eq!(paint.stroke, None);
    }

    #[test]
    fn fill_and_stroke_are_both_kept_and_stroke_is_the_group_colour() {
        let mut s = PaintStyle::default();
        s.apply("fill", "#00ff00");
        s.apply("stroke", "#ff0000");
        let paint = s.effective_paint();
        assert_eq!(paint.fill.as_deref(), Some("#00FF00"));
        assert_eq!(paint.stroke.as_deref(), Some("#FF0000"));
        assert_eq!(paint.group_color(), Some("#FF0000"));
    }

    #[test]
    fn a_zero_width_or_transparent_stroke_is_not_visible() {
        let mut s = PaintStyle::default();
        s.apply("stroke", "red");
        s.apply("stroke-width", "0");
        assert_eq!(s.effective_paint().stroke, None);
        s.apply("stroke-width", "1");
        s.apply("stroke-opacity", "0");
        assert_eq!(s.effective_paint().stroke, None);
        s.apply("stroke-opacity", "1");
        s.apply("opacity", "0");
        let paint = s.effective_paint();
        assert!(paint.is_empty(), "{paint:?}");
    }

    #[test]
    fn hidden_paint_is_empty_and_visibility_is_inherited() {
        let mut s = PaintStyle::default();
        s.apply("visibility", "hidden");
        assert!(s.effective_paint().is_empty());
        // A child does not become visible again by setting `visible` on itself? It does in SVG:
        // visibility is inherited but a child can override it.
        s.apply("visibility", "visible");
        assert!(!s.effective_paint().is_empty());
    }

    #[test]
    fn the_style_attribute_wins_over_a_presentation_attribute() {
        let mut s = PaintStyle::default();
        s.apply("stroke", "red");
        s.apply_style("stroke: blue; fill: none");
        let paint = s.effective_paint();
        assert_eq!(paint.stroke.as_deref(), Some("#0000FF"));
        assert_eq!(paint.fill, None);
    }

    #[test]
    fn length_units_do_not_matter_for_whether_a_stroke_exists() {
        let mut s = PaintStyle::default();
        s.apply("stroke", "black");
        for width in ["2px", "0.5mm", "1"] {
            s.apply("stroke-width", width);
            assert!(s.effective_paint().stroke.is_some(), "{width}");
        }
        s.apply("stroke-width", "0mm");
        assert_eq!(s.effective_paint().stroke, None);
    }
}
