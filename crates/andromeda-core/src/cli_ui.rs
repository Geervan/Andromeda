use std::env;
use std::io::{self, IsTerminal};

pub struct Palette {
    pub color: bool,
}

impl Palette {
    pub fn detect() -> Self {
        let no_color = env::var_os("NO_COLOR").is_some();
        let force_color = env::var_os("CLICOLOR_FORCE").is_some();
        let is_tty = io::stdout().is_terminal();
        let color = !no_color && (force_color || is_tty);
        if color {
            enable_windows_vt();
        }
        Self { color }
    }

    pub fn rgb(&self, r: u8, g: u8, b: u8, text: &str) -> String {
        if !self.color {
            return text.to_string();
        }
        format!("\x1b[38;2;{r};{g};{b}m{text}\x1b[0m")
    }

    pub fn bold_rgb(&self, r: u8, g: u8, b: u8, text: &str) -> String {
        if !self.color {
            return text.to_string();
        }
        format!("\x1b[1;38;2;{r};{g};{b}m{text}\x1b[0m")
    }

    pub fn lime(&self, text: &str) -> String {
        self.bold_rgb(184, 240, 86, text)
    }

    pub fn mint(&self, text: &str) -> String {
        self.rgb(94, 234, 212, text)
    }

    pub fn purple(&self, text: &str) -> String {
        self.bold_rgb(197, 163, 250, text)
    }

    pub fn amber(&self, text: &str) -> String {
        self.bold_rgb(247, 201, 72, text)
    }

    pub fn red(&self, text: &str) -> String {
        self.bold_rgb(248, 113, 113, text)
    }

    pub fn white_bold(&self, text: &str) -> String {
        if !self.color {
            return text.to_string();
        }
        format!("\x1b[1;97m{text}\x1b[0m")
    }

    pub fn dim(&self, text: &str) -> String {
        if !self.color {
            return text.to_string();
        }
        format!("\x1b[38;2;130;136;152m{text}\x1b[0m")
    }

    pub fn badge_ok(&self, text: &str) -> String {
        if !self.color {
            return format!("[{text}]");
        }
        format!("\x1b[1;38;2;17;22;8;48;2;184;240;86m {text} \x1b[0m")
    }

    pub fn badge_warn(&self, text: &str) -> String {
        if !self.color {
            return format!("[{text}]");
        }
        format!("\x1b[1;38;2;23;18;6;48;2;247;201;72m {text} \x1b[0m")
    }

    pub fn badge_purple(&self, text: &str) -> String {
        if !self.color {
            return format!("[{text}]");
        }
        format!("\x1b[1;38;2;19;13;30;48;2;197;163;250m {text} \x1b[0m")
    }
}

#[cfg(windows)]
fn enable_windows_vt() {
    use windows_sys::Win32::System::Console::{
        GetConsoleMode, GetStdHandle, SetConsoleMode, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        STD_OUTPUT_HANDLE,
    };
    unsafe {
        let handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if handle.is_null() {
            return;
        }
        let mut mode = 0u32;
        if GetConsoleMode(handle, &mut mode) != 0 {
            let _ = SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
        }
    }
}

#[cfg(not(windows))]
fn enable_windows_vt() {}

fn glyph_rows(ch: char) -> [&'static str; 5] {
    match ch {
        '>' => [
            "##...",
            ".###.",
            "..###",
            ".###.",
            "##...",
        ],
        'A' => [
            ".###.",
            "#...#",
            "#####",
            "#...#",
            "#...#",
        ],
        'N' => [
            "#...#",
            "##..#",
            "#.#.#",
            "#..##",
            "#...#",
        ],
        'D' => [
            "####.",
            "#...#",
            "#...#",
            "#...#",
            "####.",
        ],
        'R' => [
            "####.",
            "#...#",
            "####.",
            "#..#.",
            "#...#",
        ],
        'O' => [
            ".###.",
            "#...#",
            "#...#",
            "#...#",
            ".###.",
        ],
        'M' => [
            "#...#",
            "##.##",
            "#.#.#",
            "#...#",
            "#...#",
        ],
        'E' => [
            "####",
            "#...",
            "###.",
            "#...",
            "####",
        ],
        ' ' => [
            "..",
            "..",
            "..",
            "..",
            "..",
        ],
        _ => ["...", "...", "...", "...", "..."],
    }
}

fn lerp_rgb(a: (u8, u8, u8), b: (u8, u8, u8), t: f32) -> (u8, u8, u8) {
    let clamp = t.clamp(0.0, 1.0);
    (
        (a.0 as f32 + (b.0 as f32 - a.0 as f32) * clamp).round() as u8,
        (a.1 as f32 + (b.1 as f32 - a.1 as f32) * clamp).round() as u8,
        (a.2 as f32 + (b.2 as f32 - a.2 as f32) * clamp).round() as u8,
    )
}

fn gradient_color(t: f32) -> (u8, u8, u8) {
    // Andromeda signature gradient: Lime -> Mint -> Lavender -> Warm Gold
    let stops = [
        (184u8, 240u8, 86u8),
        (94u8, 234u8, 212u8),
        (197u8, 163u8, 250u8),
        (247u8, 201u8, 72u8),
    ];
    let scaled = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let idx = (scaled.floor() as usize).min(stops.len() - 2);
    lerp_rgb(stops[idx], stops[idx + 1], scaled - idx as f32)
}

pub fn print_banner(p: &Palette, version: &str) {
    let word = "> ANDROMEDA";
    let mut fg_rows: Vec<Vec<bool>> = vec![Vec::new(); 5];
    for (gi, ch) in word.chars().enumerate() {
        let rows = glyph_rows(ch);
        for r in 0..5 {
            if gi > 0 {
                fg_rows[r].push(false);
            }
            for px in rows[r].chars() {
                fg_rows[r].push(px == '#');
            }
        }
    }

    let width = fg_rows[0].len();
    let total_rows = 6;
    let total_cols = width + 1;

    println!();
    for r in 0..total_rows {
        let mut line = String::from("  ");
        for c in 0..total_cols {
            let is_fg = r < 5 && c < width && fg_rows[r][c];
            let is_shadow = !is_fg && r > 0 && c > 0 && (r - 1) < 5 && (c - 1) < width && fg_rows[r - 1][c - 1];
            if is_fg {
                let t = c as f32 / (width.max(2) - 1) as f32;
                let (cr, cg, cb) = gradient_color(t);
                if p.color {
                    line.push_str(&format!("\x1b[38;2;{cr};{cg};{cb}m█\x1b[0m"));
                } else {
                    line.push('#');
                }
            } else if is_shadow {
                if p.color {
                    line.push_str("\x1b[38;2;54;59;76m▒\x1b[0m");
                } else {
                    line.push(' ');
                }
            } else {
                line.push(' ');
            }
        }
        println!("{line}");
    }

    println!(
        "  {}  {}  {}",
        p.badge_ok(&format!("v{version}")),
        p.white_bold("Your Android. A little lighter."),
        p.dim("Zero-Java AVD & MCP Runtime")
    );
    println!();
}

pub fn visible_len(s: &str) -> usize {
    let mut len = 0usize;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            if chars.peek() == Some(&'[') {
                chars.next();
                while let Some(nc) = chars.next() {
                    if ('@'..='~').contains(&nc) {
                        break;
                    }
                }
            }
        } else {
            len += 1;
        }
    }
    len
}

pub fn print_box(p: &Palette, title: Option<&str>, lines: &[String], accent: (u8, u8, u8)) {
    let content_max = lines.iter().map(|l| visible_len(l)).max().unwrap_or(40);
    let title_w = title.map(|t| visible_len(t) + 4).unwrap_or(0);
    let inner_w = content_max.max(title_w).max(64);
    let (ar, ag, ab) = accent;

    let top = match title {
        Some(t) => {
            let t_len = visible_len(t);
            let rem = inner_w.saturating_sub(t_len + 3);
            format!(
                "  {} {} {}",
                p.rgb(ar, ag, ab, "╭─"),
                p.white_bold(t),
                p.rgb(ar, ag, ab, &format!("{}╮", "─".repeat(rem + 2)))
            )
        }
        None => format!("  {}", p.rgb(ar, ag, ab, &format!("╭{}╮", "─".repeat(inner_w + 2)))),
    };
    println!("{top}");
    for l in lines {
        let pad = inner_w.saturating_sub(visible_len(l));
        println!(
            "  {} {}{} {}",
            p.rgb(ar, ag, ab, "│"),
            l,
            " ".repeat(pad),
            p.rgb(ar, ag, ab, "│")
        );
    }
    println!(
        "  {}",
        p.rgb(ar, ag, ab, &format!("╰{}╯", "─".repeat(inner_w + 2)))
    );
}

