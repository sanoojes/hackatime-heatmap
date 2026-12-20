pub type Color = (u8, u8, u8);

pub struct Palette {
    name: &'static str,
    colors: [Color; 5],
    text_color: Color,
}

#[must_use]
pub fn level_index(value: u32, max: u32, ranges: &[u32]) -> usize {
    if value < 60 || max == 0 {
        return 0;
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
    fn get_color(&self, level: usize) -> Color {
        self.colors[level]
    }

    pub fn calculate_color(&self, value: u32, max: u32, ranges: &[u32]) -> Color {
        self.get_color(level_index(value, max, ranges))
    }

    pub fn text_color(&self) -> Color {
        self.text_color
    }

    pub fn all_colors(&self) -> &[Color; 5] {
        &self.colors
    }
}

pub fn get_palette<'a>(palletes: &'a [Palette], name: &str) -> &'a Palette {
    palletes
        .iter()
        .find(|p| p.name == name)
        .unwrap_or(&PALETTES[0]) // default to dark
}

pub fn resolve_theme_palettes(theme: &str) -> (&'static Palette, Option<&'static Palette>) {
    match theme {
        "auto" => (
            get_palette(PALETTES, "light"),
            Some(get_palette(PALETTES, "dark")),
        ),
        "catppuccin" => (
            get_palette(PALETTES, "catppuccin_light"),
            Some(get_palette(PALETTES, "catppuccin_dark")),
        ),
        _ => (get_palette(PALETTES, theme), None),
    }
}

pub const PALETTES: &[Palette] = &[
    Palette {
        name: "dark", // Github Dark
        colors: [
            (22, 27, 34),  // level 0 (no activity)
            (0, 69, 41),   // level 1
            (0, 109, 50),  // level 2
            (38, 166, 65), // level 3
            (57, 211, 83), // level 4 (most activity)
        ],
        text_color: (139, 148, 158),
    },
    Palette {
        name: "light", // Github Light
        colors: [
            (235, 237, 240), // level 0 (no activity)
            (155, 233, 168), // level 1
            (64, 196, 99),   // level 2
            (48, 161, 78),   // level 3
            (33, 110, 57),   // level 4 (most activity)
        ],
        text_color: (87, 96, 106),
    },
    Palette {
        name: "catppuccin_light", // Catppuccin Latte
        colors: [
            (204, 208, 218), // level 0 (no activity)
            (64, 160, 43),   // level 1
            (223, 142, 29),  // level 2
            (254, 100, 11),  // level 3
            (210, 15, 57),   // level 4 (most activity)
        ],
        text_color: (76, 79, 105),
    },
    Palette {
        name: "catppuccin_dark", // Catppuccin Mocha
        colors: [
            (49, 50, 68),    // level 0 (no activity)
            (166, 227, 161), // level 1
            (249, 226, 175), // level 2
            (250, 179, 135), // level 3
            (243, 139, 168), // level 4 (most activity)
        ],
        text_color: (205, 214, 244),
    },
];