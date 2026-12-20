#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    TopCenter,
    Top,
    VertCenter,
    Bottom,
    Hotbar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Hotbar,
    Box,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug)]
pub struct ArmorHudConfig {
    pub enabled: bool,
    pub anchor: Anchor,
    pub side: Side,
    pub offset_x: i32,
    pub offset_y: i32,
    pub style: Style,
    pub orientation: Orientation,
    pub show_empty: bool,
    pub adhere_offhand: bool,
    pub durability_text: bool,
    pub durability_percent: bool,
    pub off_hand_durability: bool,
    pub main_hand_durability: bool,
    pub reversed: bool,
    pub warning_shown: bool,
    pub min_durability_value: i32,
    pub min_durability_percentage: f64,
    pub warning_bob_intensity: i32,
}

impl Default for ArmorHudConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            anchor: Anchor::Hotbar,
            side: Side::Left,
            offset_x: 0,
            offset_y: 0,
            style: Style::Hotbar,
            orientation: Orientation::Horizontal,
            show_empty: false,
            adhere_offhand: true,
            durability_text: true,
            durability_percent: false,
            off_hand_durability: true,
            main_hand_durability: false,
            reversed: false,
            warning_shown: true,
            min_durability_value: 20,
            min_durability_percentage: 0.1,
            warning_bob_intensity: 3,
        }
    }
}

pub const STEP: i32 = 20;
pub const SIZE: i32 = 22;
pub const HOTBAR_OFFSET: i32 = 98;
pub const OFFHAND_OFFSET: i32 = 29;

#[derive(Clone, Copy, Debug, Default)]
pub struct PlayerState {
    pub offhand_empty: bool,
}

pub fn get_widget_rect(
    cfg: &ArmorHudConfig,
    state: &PlayerState,
    slots: usize,
    gui_w: i32,
    gui_h: i32,
) -> Option<(i32, i32, i32, i32)> {
    if !cfg.enabled || slots == 0 {
        return None;
    }
    let span = STEP * slots as i32 + 2;
    let (widget_width, widget_height) = match cfg.orientation {
        Orientation::Horizontal => (span, SIZE),
        Orientation::Vertical => (SIZE, span),
    };

    let (side_multiplier, side_offset_multiplier) = if (cfg.anchor == Anchor::Hotbar
        && cfg.side == Side::Left)
        || (cfg.anchor != Anchor::Hotbar && cfg.side == Side::Right)
    {
        (-1, -1)
    } else {
        (1, 0)
    };

    let added_hotbar_offset = if cfg.adhere_offhand && cfg.side == Side::Left && !state.offhand_empty
    {
        OFFHAND_OFFSET
    } else {
        0
    };

    let armor_widget_x = cfg.offset_x * side_multiplier
        + match cfg.anchor {
            Anchor::TopCenter => (gui_w - widget_width) / 2,
            Anchor::Top | Anchor::VertCenter | Anchor::Bottom => {
                (widget_width - gui_w) * side_offset_multiplier
            }
            Anchor::Hotbar => {
                gui_w / 2
                    + ((HOTBAR_OFFSET + added_hotbar_offset) * side_multiplier)
                    + widget_width * side_offset_multiplier
            }
        };

    let armor_widget_y = match cfg.anchor {
        Anchor::Bottom | Anchor::Hotbar => gui_h - widget_height - cfg.offset_y,
        Anchor::Top | Anchor::TopCenter => cfg.offset_y,
        Anchor::VertCenter => (gui_h - widget_height) / 2 + cfg.offset_y,
    };

    Some((armor_widget_x, armor_widget_y, widget_width, widget_height))
}

pub fn should_warn(remaining: i32, max: i32, cfg: &ArmorHudConfig) -> bool {
    if !cfg.warning_shown || max <= 0 {
        return false;
    }
    remaining <= cfg.min_durability_value
        || (remaining as f64 / max as f64) <= cfg.min_durability_percentage
}

pub fn warning_bob_offset(ticks: u64, cfg: &ArmorHudConfig) -> i32 {
    let amp = cfg.warning_bob_intensity.max(0);
    ((ticks as f64 * 0.3).sin() * amp as f64) as i32
}
