mod uku;

use std::sync::{
    Mutex,
    atomic::{AtomicU64, Ordering},
};

use mod_api::{
    self, ClientHost, ClientTickPostEvent, ComponentId, DrawContext, EquipmentSlot,
    GuiLayerPostEvent, GuiLayerPreEvent, GuiRenderPostEvent, Hooks, Host, ItemResource, ItemStack,
    PlayerFood, Registrar, RegistrationContext, SettingSpec, Tag,
};
use uku::{Anchor, ArmorHudConfig, Orientation, PlayerState, Side, Style, STEP, SIZE};

const ID: &str = "armor_hud_plus";

// Vanilla HUD / hotbar constants
const HOTBAR_SPRITE: [&str; 2] = ["hud/hotbar", "gui/sprites/hud/hotbar"];
const SLOT_EDGE: u32 = 0xFF8B_8B8B;
const SLOT_FILL: u32 = 0x9020_2020;
const HOTBAR_HALF: f32 = 91.0;
const FOOD_ABOVE_BOTTOM: f32 = 39.0;
const ICON: f32 = 9.0;
const ICON_STEP: f32 = 8.0;
const EXHAUSTION_MAX: f32 = 4.0;
const REGEN_EXHAUSTION: f32 = 6.0;

#[derive(Clone, Copy, Debug, PartialEq)]
struct FoodValues {
    nutrition: i32,
    saturation: f32,
}

#[derive(Default)]
struct ModState {
    ticks: AtomicU64,
    food_hold_start: Mutex<Option<u64>>,
}

impl ModState {
    fn tick(&self) -> u64 {
        self.ticks.fetch_add(1, Ordering::Relaxed) + 1
    }

    fn current_tick(&self) -> u64 {
        self.ticks.load(Ordering::Relaxed)
    }

    fn update_food_hold(&self, holding_food: bool, now: u64) {
        let mut guard = self.food_hold_start.lock().unwrap_or_else(|e| e.into_inner());
        if holding_food {
            if guard.is_none() {
                *guard = Some(now);
            }
        } else {
            *guard = None;
        }
    }

    fn food_flash_alpha(&self) -> f32 {
        let guard = self.food_hold_start.lock().unwrap_or_else(|e| e.into_inner());
        let Some(start) = *guard else {
            return 0.0;
        };
        let held_ticks = self.current_tick().saturating_sub(start) as f64;
        let phase = (held_ticks + 4.0).rem_euclid(32.0);
        let unclamped = if phase < 16.0 {
            -0.5 + phase * 0.125
        } else {
            1.5 - (phase - 16.0) * 0.125
        };
        (unclamped.clamp(0.0, 1.0) * 0.65) as f32
    }
}

#[derive(Default)]
struct ArmorHudAppleSkin {
    state: ModState,
}

fn toggle(host: &dyn ClientHost, key: &str, default: bool) -> bool {
    host.setting_bool(key).unwrap_or(default)
}

fn read_armor_cfg(host: &dyn ClientHost) -> ArmorHudConfig {
    ArmorHudConfig {
        enabled: toggle(host, "armor_enabled", true),
        anchor: Anchor::Hotbar,
        side: if toggle(host, "armor_right_side", false) {
            Side::Right
        } else {
            Side::Left
        },
        offset_x: host.setting_f64("armor_offset_x").unwrap_or(0.0) as i32,
        offset_y: host.setting_f64("armor_offset_y").unwrap_or(0.0) as i32,
        style: if !toggle(host, "armor_frame", true) {
            Style::None
        } else if toggle(host, "armor_hotbar_style", true) {
            Style::Hotbar
        } else {
            Style::Box
        },
        orientation: if toggle(host, "armor_vertical", false) {
            Orientation::Vertical
        } else {
            Orientation::Horizontal
        },
        show_empty: toggle(host, "armor_show_empty", false),
        adhere_offhand: toggle(host, "armor_adhere_offhand", true),
        durability_text: toggle(host, "durability_text", true),
        durability_percent: toggle(host, "durability_percent", false),
        off_hand_durability: toggle(host, "show_offhand", true),
        main_hand_durability: toggle(host, "show_mainhand", false),
        reversed: toggle(host, "armor_reversed", false),
        warning_shown: toggle(host, "warning_shown", true),
        min_durability_value: host.setting_f64("min_durability").unwrap_or(20.0) as i32,
        min_durability_percentage: 0.1,
        warning_bob_intensity: 3,
    }
}

fn stack_max_damage(host: &dyn Host, stack: &ItemStack) -> Option<u32> {
    if let Some(id) = ComponentId::new("minecraft:max_damage")
        && let Some(Tag::Int(max)) = ItemResource::of(stack).value(host, &id)
        && max > 0
    {
        return Some(max as u32);
    }
    host.max_damage(stack.item()).filter(|&m| m > 0)
}

fn durability_color(frac: f64) -> u32 {
    if frac > 0.6 {
        0xFF55_FF55
    } else if frac > 0.3 {
        0xFFFF_FF55
    } else if frac > 0.15 {
        0xFFFF_AA00
    } else {
        0xFFFF_5555
    }
}

fn draw_slot_frames(draw: &mut dyn DrawContext, cfg: &ArmorHudConfig, x: f32, y: f32, slots: usize) {
    match cfg.style {
        Style::None => {}
        Style::Box => {
            let (w, h) = match cfg.orientation {
                Orientation::Horizontal => (slots as f32 * STEP as f32 + 2.0, SIZE as f32),
                Orientation::Vertical => (SIZE as f32, slots as f32 * STEP as f32 + 2.0),
            };
            draw.fill([x, y, w, h], SLOT_FILL);
        }
        Style::Hotbar => {
            if cfg.orientation == Orientation::Horizontal {
                let width = slots as f32 * STEP as f32 + 2.0;
                let left = [0.0, 0.0, width - 1.0, SIZE as f32];
                let right = [181.0, 0.0, 1.0, SIZE as f32];
                for name in HOTBAR_SPRITE {
                    if draw.sprite(name, left, [x, y, width - 1.0, SIZE as f32], None) {
                        draw.sprite(name, right, [x + width - 1.0, y, 1.0, SIZE as f32], None);
                        return;
                    }
                }
                draw.fill([x, y, width, SIZE as f32], SLOT_EDGE);
                for i in 0..slots {
                    let sx = x + 2.0 + i as f32 * STEP as f32;
                    draw.fill([sx, y + 2.0, (STEP - 2) as f32, (SIZE - 4) as f32], SLOT_FILL);
                }
            } else {
                for i in 0..slots {
                    let sy = y + i as f32 * STEP as f32;
                    let left = [0.0, 0.0, (SIZE - 1) as f32, SIZE as f32];
                    let right = [181.0, 0.0, 1.0, SIZE as f32];
                    let mut drew = false;
                    for name in HOTBAR_SPRITE {
                        if draw.sprite(name, left, [x, sy, (SIZE - 1) as f32, SIZE as f32], None) {
                            draw.sprite(name, right, [x + (SIZE - 1) as f32, sy, 1.0, SIZE as f32], None);
                            drew = true;
                            break;
                        }
                    }
                    if !drew {
                        draw.fill([x, sy, SIZE as f32, SIZE as f32], SLOT_EDGE);
                        draw.fill([x + 2.0, sy + 2.0, (SIZE - 4) as f32, (SIZE - 4) as f32], SLOT_FILL);
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// AppleSkin helpers (resource-pack-adaptive golden outline around any 9x9 hunger icon)
// ---------------------------------------------------------------------------------------------

fn shown_food(host: &dyn ClientHost) -> Option<PlayerFood> {
    let player = host.local_player()?;
    let world: &dyn Host = host;
    let survival =
        player.is_creative(world) == Some(false) && player.is_spectator(world) == Some(false);
    let mounted = player
        .entity()
        .vehicle(world)
        .and_then(|v| host.living(v))
        .is_some_and(|v| v.health(world).is_some());
    if !survival || mounted {
        return None;
    }
    player.food(world)
}

fn food_values(host: &dyn Host, stack: &ItemStack) -> Option<FoodValues> {
    let id = ComponentId::new("minecraft:food")?;
    let Tag::Compound(food) = ItemResource::of(stack).value(host, &id)? else {
        return None;
    };
    let number = |key: &str| match food.get(&key.into())? {
        Tag::Byte(n) => Some(f64::from(*n)),
        Tag::Short(n) => Some(f64::from(*n)),
        Tag::Int(n) => Some(f64::from(*n)),
        Tag::Long(n) => Some(*n as f64),
        Tag::Float(bits) => Some(f64::from(f32::from_bits(*bits))),
        Tag::Double(bits) => Some(f64::from_bits(*bits)),
        _ => None,
    };
    Some(FoodValues {
        nutrition: number("nutrition")? as i32,
        saturation: number("saturation").unwrap_or(0.0) as f32,
    })
}

fn held_food(host: &dyn ClientHost) -> Option<FoodValues> {
    let player = host.local_player()?;
    let world: &dyn Host = host;
    let living = host.living(player.entity())?;
    [EquipmentSlot::MainHand, EquipmentSlot::OffHand]
        .into_iter()
        .filter_map(|slot| living.equipment(world, slot))
        .find_map(|stack| food_values(world, &stack))
}

fn food_row(size: [f32; 2]) -> (f32, f32) {
    ((size[0] / 2.0).floor() + HOTBAR_HALF, size[1] - FOOD_ABOVE_BOTTOM)
}

fn tint_color(alpha: u8, rgb: u32) -> u32 {
    ((alpha as u32) << 24) | (rgb & 0x00FF_FFFF)
}

/// Draws a golden pixel outline wrapping *around* each saturated 9x9 hunger icon
/// (full, 3/4, half, or quarter from the right) plus a soft golden tint over the pack's sprite.
fn draw_saturation_overlay(
    draw: &mut dyn DrawContext,
    right: f32,
    top: f32,
    from_sat: f32,
    to_sat: f32,
    alpha: f32,
) {
    let to_sat = to_sat.clamp(0.0, 20.0);
    let from_sat = from_sat.clamp(0.0, to_sat);
    let start_idx = (from_sat / 2.0).floor() as usize;
    let end_idx = (to_sat / 2.0).ceil() as usize;
    let src = [0.0, 0.0, ICON, ICON];
    let gold_rgb = 0x00FF_D426;

    for i in start_idx..end_idx.min(10) {
        let icon_sat = (to_sat - i as f32 * 2.0).clamp(0.0, 2.0);
        if icon_sat <= 0.05 {
            continue;
        }
        let x = right - i as f32 * ICON_STEP - ICON;

        // Soft golden tint on the resource pack's own icon
        let sprite_name = if icon_sat >= 1.5 { "hud/food_full" } else { "hud/food_half" };
        let sprite_alpha = ((if icon_sat < 0.5 { 60.0 } else { 110.0 }) * alpha) as u8;
        draw.sprite(sprite_name, src, [x, top, ICON, ICON], Some(tint_color(sprite_alpha, gold_rgb)));

        // Crisp 1px rounded golden outline around the icon (right-to-left)
        let edge = tint_color((245.0 * alpha) as u8, gold_rgb);
        let soft = tint_color((140.0 * alpha) as u8, gold_rgb);

        if icon_sat >= 1.55 {
            // Full icon: wrap all 4 sides cleanly (rounded corners)
            draw.fill([x + 1.0, top, 7.0, 1.0], edge);       // top
            draw.fill([x + 1.0, top + 8.0, 7.0, 1.0], edge); // bottom
            draw.fill([x, top + 1.0, 1.0, 7.0], edge);       // left
            draw.fill([x + 8.0, top + 1.0, 1.0, 7.0], edge); // right
            draw.fill([x + 1.0, top + 1.0, 7.0, 7.0], tint_color((36.0 * alpha) as u8, gold_rgb));
        } else if icon_sat >= 0.95 {
            // Half icon: wrap right half (right edge + right half of top & bottom)
            draw.fill([x + 4.0, top, 4.0, 1.0], edge);       // top-right
            draw.fill([x + 4.0, top + 8.0, 4.0, 1.0], edge); // bottom-right
            draw.fill([x + 8.0, top + 1.0, 1.0, 7.0], edge); // right
            draw.fill([x + 4.0, top + 1.0, 4.0, 7.0], tint_color((30.0 * alpha) as u8, gold_rgb));
        } else if icon_sat >= 0.45 {
            // Quarter-half icon: wrap top-right & right edge
            draw.fill([x + 5.0, top, 3.0, 1.0], edge);
            draw.fill([x + 8.0, top + 1.0, 1.0, 5.0], edge);
            draw.fill([x + 6.0, top + 8.0, 2.0, 1.0], soft);
        } else {
            // Sliver: subtle top-right corner accent
            draw.fill([x + 6.0, top, 2.0, 1.0], soft);
            draw.fill([x + 8.0, top + 1.0, 1.0, 3.0], soft);
        }
    }
}

fn estimated_health(food: i32, saturation: f32, exhaustion: f32, values: FoodValues) -> f32 {
    let mut food = (food + values.nutrition).min(20);
    if food < 18 {
        return 0.0;
    }
    let mut saturation = (saturation + values.saturation).min(food as f32);
    let mut exhaustion = exhaustion.max(0.0);
    if !exhaustion.is_finite() || !saturation.is_finite() {
        return 0.0;
    }
    let mut health = 0.0;
    for _ in 0..400 {
        if food < 18 {
            break;
        }
        while exhaustion >= EXHAUSTION_MAX {
            exhaustion -= EXHAUSTION_MAX;
            if saturation > 0.0 {
                saturation = (saturation - 1.0).max(0.0);
            } else {
                food -= 1;
            }
        }
        if food >= 20 && saturation > f32::MIN_POSITIVE {
            let limited = saturation.min(REGEN_EXHAUSTION);
            let gain = (limited / REGEN_EXHAUSTION).min(1.0);
            health += gain;
            exhaustion += limited;
        } else if food >= 18 {
            health += 1.0;
            exhaustion += REGEN_EXHAUSTION;
        }
    }
    health
}

#[mod_api::horizon_mod]
impl Hooks for ArmorHudAppleSkin {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        let specs = [
            // Armor HUD settings
            SettingSpec::toggle("armor_enabled", "Armor HUD Enabled", true),
            SettingSpec::toggle("armor_in_screens", "Show in Chat / Pause / Inventory", true),
            SettingSpec::toggle("armor_right_side", "Place on Right Side of Hotbar", false),
            SettingSpec::toggle("armor_vertical", "Vertical Layout", false),
            SettingSpec::toggle("armor_frame", "Show Background Frame", true),
            SettingSpec::toggle("armor_hotbar_style", "Vanilla Hotbar Slot Style", true),
            SettingSpec::toggle("armor_show_empty", "Show Empty Armor Slots", false),
            SettingSpec::toggle("armor_adhere_offhand", "Shift Around Offhand Slot", true),
            SettingSpec::toggle("show_offhand", "Show Offhand Item", true),
            SettingSpec::toggle("show_mainhand", "Show Mainhand Item", false),
            SettingSpec::toggle("armor_reversed", "Reverse Slot Order", false),
            SettingSpec::toggle("durability_text", "Show Durability Number", true),
            SettingSpec::toggle("durability_percent", "Show Durability as %", false),
            SettingSpec::toggle("warning_shown", "Low Durability Warning (!)", true),
            SettingSpec::range("min_durability", "Low Durability Threshold", 1.0, 100.0, 1.0, 20.0),
            SettingSpec::range("armor_offset_x", "Horizontal Offset (X)", -200.0, 200.0, 1.0, 0.0),
            SettingSpec::range("armor_offset_y", "Vertical Offset (Y)", -200.0, 200.0, 1.0, 0.0),
            // AppleSkin settings
            SettingSpec::toggle("appleskin", "Enable AppleSkin (Pack-Adaptive)", true),
            SettingSpec::toggle("appleskin_exhaustion", "AppleSkin: Exhaustion Bar", true),
            SettingSpec::toggle("appleskin_saturation", "AppleSkin: Saturation Outline", true),
            SettingSpec::toggle("appleskin_preview", "AppleSkin: Held Food Preview", true),
        ];
        for spec in specs {
            let _ = r.register_setting(spec);
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let now = self.state.tick();
        if !host.playing() {
            self.state.update_food_hold(false, now);
            return;
        }
        let holding = held_food(host).is_some();
        self.state.update_food_hold(holding, now);
    }

    fn gui_layer_pre(&self, host: &dyn ClientHost, event: &mut GuiLayerPreEvent<'_>) -> mod_api::Flow {
        if event.layer == "minecraft:player_health"
            && host.on(ID)
            && toggle(host, "appleskin", true)
            && toggle(host, "appleskin_exhaustion", true)
            && let Some(food) = shown_food(host)
        {
            let draw = &mut *event.draw;
            let (right, top) = food_row(draw.size());
            let w = ((food.exhaustion / EXHAUSTION_MAX).clamp(0.0, 1.0) * 81.0).round();
            if w > 0.0 {
                draw.fill([right - w, top, w, ICON], 0x48FF_FFFF);
            }
        }
        mod_api::Flow::Continue
    }

    fn gui_layer_post(&self, host: &dyn ClientHost, event: &mut GuiLayerPostEvent<'_>) {
        if event.layer != "minecraft:player_health"
            || !host.on(ID)
            || !toggle(host, "appleskin", true)
        {
            return;
        }
        let Some(food) = shown_food(host) else {
            return;
        };
        let draw = &mut *event.draw;
        let (right, top) = food_row(draw.size());

        // 1. Current saturation (golden outline around icons, adapts to any pack)
        if toggle(host, "appleskin_saturation", true) && food.saturation > 0.0 {
            draw_saturation_overlay(draw, right, top, 0.0, food.saturation, 1.0);
        }

        // 2. Held food preview
        if !toggle(host, "appleskin_preview", true) {
            return;
        }
        let Some(values) = held_food(host) else {
            return;
        };
        let alpha = self.state.food_flash_alpha();
        if alpha <= 0.02 {
            return;
        }
        let a_byte = (alpha * 255.0) as u8;
        let src = [0.0, 0.0, ICON, ICON];

        if values.nutrition > 0 {
            let modified = (food.level + values.nutrition).clamp(0, 20);
            let start = (food.level / 2).max(0);
            let end = (modified + 1) / 2;
            for i in start..end {
                let x = right - i as f32 * ICON_STEP - ICON;
                let half = i * 2 + 1 == modified;
                draw.sprite(
                    "hud/food_empty",
                    src,
                    [x, top, ICON, ICON],
                    Some(tint_color(a_byte / 3, 0x00FF_FFFF)),
                );
                draw.sprite(
                    if half { "hud/food_half" } else { "hud/food_full" },
                    src,
                    [x, top, ICON, ICON],
                    Some(tint_color(a_byte, 0x00FF_FFFF)),
                );
            }
        }

        let new_food = (food.level + values.nutrition).min(20) as f32;
        let gained_sat = (new_food - food.saturation).min(values.saturation).max(0.0);
        if toggle(host, "appleskin_saturation", true) && gained_sat > 0.05 {
            draw_saturation_overlay(
                draw,
                right,
                top,
                food.saturation,
                food.saturation + gained_sat,
                (alpha / 0.65).clamp(0.0, 1.0),
            );
        }

        if let Some(player) = host.local_player()
            && let Some(living) = host.living(player.entity())
            && let Some(health) = living.health(host)
            && health < 20.0
        {
            let gain = estimated_health(food.level, food.saturation, food.exhaustion, values);
            if gain > 0.0 {
                let current_hp = health.ceil() as i32;
                let target_hp = ((health + gain).ceil() as i32).min(20);
                let left = (draw.size()[0] / 2.0).floor() - HOTBAR_HALF;
                let start = (current_hp / 2).max(0);
                let end = (target_hp + 1) / 2;
                for i in start..end.min(10) {
                    let hx = left + i as f32 * ICON_STEP;
                    let half = i * 2 + 1 == target_hp;
                    draw.sprite(
                        "hud/heart/container",
                        src,
                        [hx, top, ICON, ICON],
                        Some(tint_color(a_byte / 3, 0x00FF_FFFF)),
                    );
                    draw.sprite(
                        if half { "hud/heart/half" } else { "hud/heart/full" },
                        src,
                        [hx, top, ICON, ICON],
                        Some(tint_color(a_byte, 0x00FF_FFFF)),
                    );
                }
            }
        }
    }

    fn gui_render_post(&self, host: &dyn ClientHost, event: &mut GuiRenderPostEvent<'_>) {
        if event.gui_hidden || !host.on(ID) {
            return;
        }
        if !toggle(host, "armor_in_screens", true) && !host.playing() {
            return;
        }
        let cfg = read_armor_cfg(host);
        if !cfg.enabled {
            return;
        }
        let Some(player) = host.local_player() else {
            return;
        };
        let world: &dyn Host = host;
        let Some(living) = host.living(player.entity()) else {
            return;
        };

        let mut slot_list = Vec::with_capacity(6);
        let armor_order = if cfg.reversed {
            [EquipmentSlot::Head, EquipmentSlot::Chest, EquipmentSlot::Legs, EquipmentSlot::Feet]
        } else {
            [EquipmentSlot::Feet, EquipmentSlot::Legs, EquipmentSlot::Chest, EquipmentSlot::Head]
        };
        for slot in armor_order {
            slot_list.push(living.equipment(world, slot));
        }
        if cfg.off_hand_durability {
            let off = living.equipment(world, EquipmentSlot::OffHand);
            if off.as_ref().is_some_and(|s| stack_max_damage(world, s).is_some()) {
                slot_list.push(off);
            }
        }
        if cfg.main_hand_durability {
            let main = living.equipment(world, EquipmentSlot::MainHand);
            if main.as_ref().is_some_and(|s| stack_max_damage(world, s).is_some()) {
                slot_list.push(main);
            }
        }

        let items: Vec<Option<ItemStack>> = if cfg.show_empty {
            if slot_list.iter().any(|s| s.is_some()) {
                slot_list
            } else {
                Vec::new()
            }
        } else {
            slot_list.into_iter().filter(|s| s.is_some()).collect()
        };

        let offhand_empty = living.equipment(world, EquipmentSlot::OffHand).is_none();
        let p_state = PlayerState { offhand_empty };

        let draw = &mut *event.batch;
        let size = draw.size();
        let Some((rx, ry, _, _)) =
            uku::get_widget_rect(&cfg, &p_state, items.len(), size[0] as i32, size[1] as i32)
        else {
            return;
        };
        let base_x = rx as f32;
        let base_y = ry as f32;

        draw_slot_frames(draw, &cfg, base_x, base_y, items.len());

        let now_ticks = self.state.current_tick();
        for (i, slot_opt) in items.iter().enumerate() {
            let Some(stack) = slot_opt else {
                continue;
            };
            let (sx, sy) = match cfg.orientation {
                Orientation::Horizontal => (base_x + i as f32 * STEP as f32, base_y),
                Orientation::Vertical => (base_x, base_y + i as f32 * STEP as f32),
            };

            let mut bob = 0.0_f32;
            let mut warn = false;
            let mut dur_info: Option<(i32, i32)> = None;

            if let Some(max) = stack_max_damage(world, stack) {
                let rem = max.saturating_sub(stack.damage()) as i32;
                let max_i = max as i32;
                dur_info = Some((rem, max_i));
                if uku::should_warn(rem, max_i, &cfg) {
                    warn = true;
                    bob = uku::warning_bob_offset(now_ticks, &cfg) as f32;
                }
            }

            draw.item_stack(stack, [sx + 3.0, sy + 3.0 + bob], 16.0);

            if warn {
                draw.text("!", [sx + 16.0, sy + 1.0], 0xFFFF_3333, true);
            }

            if cfg.durability_text
                && let Some((rem, max_i)) = dur_info
                && max_i > 0
            {
                let frac = (rem as f64 / max_i as f64).clamp(0.0, 1.0);
                let label = if cfg.durability_percent {
                    format!("{}%", (frac * 100.0).round() as i32)
                } else {
                    format!("{rem}")
                };
                let color = durability_color(frac);
                let tw = draw.text_width(&label);
                match cfg.orientation {
                    Orientation::Horizontal => {
                        let tx = sx + (SIZE as f32 - tw) / 2.0;
                        let ty = sy - 10.0;
                        draw.text(&label, [tx, ty], color, true);
                    }
                    Orientation::Vertical => {
                        let tx = if cfg.side == Side::Right {
                            sx - tw - 3.0
                        } else {
                            sx + SIZE as f32 + 2.0
                        };
                        let ty = sy + 7.0;
                        draw.text(&label, [tx, ty], color, true);
                    }
                }
            }
        }
    }
}
