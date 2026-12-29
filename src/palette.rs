pub type Color = (u8, u8, u8);

pub struct Palette {
    name: &'static str,
    colors: [Color; 5],
    text_color: Color,
}

#[must_use]
pub fn level_index(value: u32, max: u32, ranges: &[u32]) -> usize {
    if value == 0 {
        return 0;
    }
    if max == 0 {
        return 1;
    }

    let [r4, r3, r2, ..] = ranges else {
        return 1;
    };

    let scaled = u64::from(value) * 100;
    let max = u64::from(max);
    if scaled >= u64::from(*r4) * max {
        4
    } else if scaled >= u64::from(*r3) * max {
        3
    } else if scaled >= u64::from(*r2) * max {
        2
    } else {
        1
    }
}

impl Palette {
    pub fn text_color(&self) -> Color {
        self.text_color
    }

    pub fn all_colors(&self) -> &[Color; 5] {
        &self.colors
    }
}

fn get_palette(name: &str) -> &'static Palette {
    PALETTES
        .iter()
        .find(|p| p.name == name)
        .unwrap_or(&PALETTES[0])
}

pub fn resolve_theme_palettes(theme: &str) -> (&'static Palette, Option<&'static Palette>) {
    match theme {
        "auto" => (get_palette("light"), Some(get_palette("dark"))),
        "catppuccin" => (
            get_palette("catppuccin_light"),
            Some(get_palette("catppuccin_dark")),
        ),
        _ => (get_palette(theme), None),
    }
}

pub const PALETTES: &[Palette] = &[
    Palette {
        name: "dark", // GitHub Dark
        colors: [
            (22, 27, 34),
            (0, 69, 41),
            (0, 109, 50),
            (38, 166, 65),
            (57, 211, 83),
        ],
        text_color: (139, 148, 158),
    },
    Palette {
        name: "light", // GitHub Light
        colors: [
            (235, 237, 240),
            (155, 233, 168),
            (64, 196, 99),
            (48, 161, 78),
            (33, 110, 57),
        ],
        text_color: (87, 96, 106),
    },
    Palette {
        name: "catppuccin_light", // Catppuccin Latte
        colors: [
            (204, 208, 218),
            (64, 160, 43),
            (223, 142, 29),
            (254, 100, 11),
            (210, 15, 57),
        ],
        text_color: (76, 79, 105),
    },
    Palette {
        name: "catppuccin_dark", // Catppuccin Mocha
        colors: [
            (49, 50, 68),
            (166, 227, 161),
            (249, 226, 175),
            (250, 179, 135),
            (243, 139, 168),
        ],
        text_color: (205, 214, 244),
    },
];
