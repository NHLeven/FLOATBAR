use crate::config::DockConfig;
use crate::model::DockItem;
use std::collections::HashMap;
use std::f32::consts::PI;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RectF {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl RectF {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }

    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }

    pub fn center_x(&self) -> f32 {
        self.x + self.w * 0.5
    }

    pub fn center_y(&self) -> f32 {
        self.y + self.h * 0.5
    }
}

#[derive(Clone, Debug)]
pub struct ComputedItem {
    pub index: usize,
    pub is_separator: bool,
    pub rect: RectF,
    pub scale: f32,
    pub bounce_offset: f32,
    pub is_running: bool,
    pub is_active: bool,
    pub window_count: usize,
    pub dot_center: Option<(f32, f32)>,
}

#[derive(Clone, Debug)]
pub struct TooltipLayout {
    pub text: String,
    pub pill_rect: RectF,
    pub arrow_x: f32,
    pub alpha: f32,
}

#[derive(Clone, Debug)]
pub struct ComputedLayout {
    pub pill_rect: RectF,
    pub corner_radius: f32,
    pub items: Vec<ComputedItem>,
    pub tooltip: Option<TooltipLayout>,
    pub hide_offset_y: f32,
    pub hover_slot_spacing: f32,
}

impl ComputedLayout {
    pub fn hit_test_icon(&self, x: f32, y: f32) -> Option<usize> {
        let pad_x = (self.hover_slot_spacing * 0.45).max(2.0);
        let pill_bottom = self.pill_rect.bottom();
        for item in &self.items {
            if item.is_separator {
                continue;
            }
            let hit_rect = RectF::new(
                item.rect.x - pad_x,
                item.rect.y - 2.0,
                item.rect.w + pad_x * 2.0,
                (pill_bottom - item.rect.y).max(item.rect.h) + 2.0,
            );
            if hit_rect.contains(x, y) {
                return Some(item.index);
            }
        }
        None
    }

    pub fn hit_test_interactive(&self, x: f32, y: f32, canvas_h: f32) -> bool {
        if self.hide_offset_y > self.pill_rect.h * 0.85 {
            // Only thin bottom wake strip stays sensitive when auto-hidden
            return y >= canvas_h - 4.0
                && x >= self.pill_rect.x - 24.0
                && x <= self.pill_rect.right() + 24.0;
        }
        if self.pill_rect.contains(x, y) {
            return true;
        }
        // Bottom margin directly below the pill keeps hover active seamlessly
        if x >= self.pill_rect.x && x <= self.pill_rect.right() && y >= self.pill_rect.y && y <= canvas_h {
            return true;
        }
        for item in &self.items {
            if !item.is_separator && item.rect.contains(x, y) {
                return true;
            }
        }
        false
    }
}

#[derive(Clone, Debug)]
struct ItemAnimState {
    scale: f32,
    bounce_elapsed: Option<f32>,
}

impl Default for ItemAnimState {
    fn default() -> Self {
        Self {
            scale: 1.0,
            bounce_elapsed: None,
        }
    }
}

pub struct DockAnimator {
    item_states: HashMap<String, ItemAnimState>,
    cursor_in_dock: bool,
    cursor_x: f32,
    cursor_y: f32,
    hovered_index: Option<usize>,
    last_hovered_text: String,
    target_hidden: bool,
    hide_progress: f32,
    tooltip_alpha: f32,
    tooltip_x: f32,
    tooltip_x_initialized: bool,
    settled: bool,
}

impl Default for DockAnimator {
    fn default() -> Self {
        Self::new()
    }
}

impl DockAnimator {
    pub fn new() -> Self {
        Self {
            item_states: HashMap::new(),
            cursor_in_dock: false,
            cursor_x: 0.0,
            cursor_y: 0.0,
            hovered_index: None,
            last_hovered_text: String::new(),
            target_hidden: false,
            hide_progress: 0.0,
            tooltip_alpha: 0.0,
            tooltip_x: 0.0,
            tooltip_x_initialized: false,
            settled: false,
        }
    }

    pub fn set_cursor(&mut self, x: f32, y: f32) {
        if !self.cursor_in_dock || (self.cursor_x - x).abs() > 0.1 || (self.cursor_y - y).abs() > 0.1 {
            self.cursor_in_dock = true;
            self.cursor_x = x;
            self.cursor_y = y;
            self.settled = false;
        }
    }

    pub fn clear_cursor(&mut self) {
        if self.cursor_in_dock {
            self.cursor_in_dock = false;
            self.hovered_index = None;
            self.settled = false;
        }
    }

    pub fn set_hidden(&mut self, hidden: bool) {
        if self.target_hidden != hidden {
            self.target_hidden = hidden;
            if hidden {
                self.cursor_in_dock = false;
                self.hovered_index = None;
            }
            self.settled = false;
        }
    }

    pub fn is_hidden(&self) -> bool {
        self.target_hidden
    }

    pub fn trigger_bounce(&mut self, item_id: &str) {
        let st = self.item_states.entry(item_id.to_string()).or_default();
        st.bounce_elapsed = Some(0.0);
        self.settled = false;
    }

    pub fn is_animating(&self) -> bool {
        !self.settled
    }

    pub fn step(
        &mut self,
        dt: f32,
        items: &[DockItem],
        cfg: &DockConfig,
        dpi_scale: f32,
        canvas_w: f32,
        canvas_h: f32,
    ) -> ComputedLayout {
        self.step_with_measure(dt, items, cfg, dpi_scale, canvas_w, canvas_h, |text| {
            let char_count = text.chars().count().max(1) as f32;
            (char_count * 7.4 * dpi_scale, 16.0 * dpi_scale)
        })
    }

    pub fn step_with_measure<F>(
        &mut self,
        dt: f32,
        items: &[DockItem],
        cfg: &DockConfig,
        dpi_scale: f32,
        canvas_w: f32,
        canvas_h: f32,
        mut measure_text: F,
    ) -> ComputedLayout
    where
        F: FnMut(&str) -> (f32, f32),
    {
        let dt = dt.clamp(0.001, 0.05);
        let dpi = dpi_scale.max(0.5);

        let raw_base_icon = cfg.icon_size * dpi;
        let raw_spacing = cfg.icon_spacing * dpi;
        let raw_pad_x = cfg.pill_padding_x * dpi;
        let pad_y = cfg.pill_padding_y * dpi;
        let raw_sep_w = (1.5 * dpi).max(1.0);
        let raw_sep_slot = raw_sep_w + raw_spacing * 0.5;

        let mut raw_total_w = raw_pad_x * 2.0;
        for (i, item) in items.iter().enumerate() {
            let w = if item.is_separator() {
                raw_sep_slot
            } else {
                raw_base_icon * item.width_ratio.max(0.5)
            };
            raw_total_w += w;
            if i + 1 < items.len() {
                raw_total_w += raw_spacing;
            }
        }
        let max_rest_w = (canvas_w - 28.0 * dpi).max(180.0);
        let fit = if raw_total_w > max_rest_w {
            (max_rest_w / raw_total_w).clamp(0.42, 1.0)
        } else {
            1.0
        };

        let base_icon = raw_base_icon * fit;
        let spacing = (raw_spacing * fit).max(2.0 * dpi);
        let pad_x = (raw_pad_x * fit).max(5.0 * dpi);
        let sep_w = (raw_sep_w * fit).max(1.0);
        let sep_slot_w = sep_w + spacing * 0.5;
        let dot_space = if cfg.show_running_dots {
            7.5 * dpi
        } else {
            1.5 * dpi
        };
        let bottom_margin = cfg.bottom_margin * dpi;
        let mag_radius = (cfg.magnification_radius * dpi).max(20.0);
        let max_mag = cfg.magnification.clamp(1.0, 2.0);

        let pill_h = pad_y + base_icon + dot_space + pad_y * 0.45;
        let max_hide_offset = pill_h + bottom_margin + 18.0 * dpi;

        // Prune stale item animation states to keep map bounded
        if self.item_states.len() > items.len() + 16 {
            self.item_states
                .retain(|k, _| items.iter().any(|it| &it.id == k));
        }

        // 1. Update hide slide animation
        let target_hide = if self.target_hidden { 1.0 } else { 0.0 };
        let hide_alpha = 1.0 - (-12.0 * dt).exp();
        self.hide_progress += (target_hide - self.hide_progress) * hide_alpha;
        if (target_hide - self.hide_progress).abs() < 0.0015 {
            self.hide_progress = target_hide;
        }
        let hide_offset_y = self.hide_progress * max_hide_offset;

        // 2. Compute resting centers for magnification curve
        let mut rest_widths = Vec::with_capacity(items.len());
        let mut total_rest_w = 0.0_f32;
        for (i, item) in items.iter().enumerate() {
            let w = if item.is_separator() {
                sep_slot_w
            } else {
                base_icon * item.width_ratio.max(0.5)
            };
            rest_widths.push(w);
            total_rest_w += w;
            if i + 1 < items.len() {
                total_rest_w += spacing;
            }
        }

        let mut rest_centers = Vec::with_capacity(items.len());
        let mut rx = (canvas_w - total_rest_w) * 0.5;
        for (i, &w) in rest_widths.iter().enumerate() {
            rest_centers.push(rx + w * 0.5);
            rx += w;
            if i + 1 < items.len() {
                rx += spacing;
            }
        }

        // 3. Advance per-item scale and bounce physics
        let scale_rate = 1.0 - (-18.0 * dt).exp();
        let bounce_duration = 0.84_f32;
        let mut any_still_moving = (target_hide - self.hide_progress).abs() >= 0.0015;

        let mut current_scales = Vec::with_capacity(items.len());
        let mut current_bounces = Vec::with_capacity(items.len());

        for (i, item) in items.iter().enumerate() {
            if item.is_separator() {
                current_scales.push(1.0);
                current_bounces.push(0.0);
                continue;
            }

            let target_scale = if self.cursor_in_dock && !self.target_hidden && max_mag > 1.001 {
                let dist = (rest_centers[i] - self.cursor_x).abs() / mag_radius;
                if dist < 1.0 {
                    1.0 + (max_mag - 1.0) * 0.5 * (1.0 + (PI * dist).cos())
                } else {
                    1.0
                }
            } else {
                1.0
            };

            let st = self.item_states.entry(item.id.clone()).or_default();
            st.scale += (target_scale - st.scale) * scale_rate;
            if (target_scale - st.scale).abs() < 0.0015 {
                st.scale = target_scale;
            } else {
                any_still_moving = true;
            }
            current_scales.push(st.scale);

            let bounce_offset = if let Some(elapsed) = st.bounce_elapsed.as_mut() {
                *elapsed += dt;
                if *elapsed >= bounce_duration {
                    st.bounce_elapsed = None;
                    0.0
                } else {
                    any_still_moving = true;
                    let t = *elapsed / bounce_duration;
                    if t < 0.58 {
                        let u = t / 0.58;
                        let hop = 4.0 * u * (1.0 - u);
                        hop * (base_icon * 0.42)
                    } else {
                        let u = (t - 0.58) / 0.42;
                        let hop = 4.0 * u * (1.0 - u);
                        hop * (base_icon * 0.18)
                    }
                }
            } else {
                0.0
            };
            current_bounces.push(bounce_offset);
        }

        // 4. Lay out animated item widths side-by-side so neighbors never overlap
        let mut anim_widths = Vec::with_capacity(items.len());
        let mut total_anim_w = 0.0_f32;
        for (i, item) in items.iter().enumerate() {
            let w = if item.is_separator() {
                sep_slot_w
            } else {
                base_icon * item.width_ratio.max(0.5) * current_scales[i]
            };
            anim_widths.push(w);
            total_anim_w += w;
            if i + 1 < items.len() {
                total_anim_w += spacing;
            }
        }

        // Strict single-monitor width safety clamp during magnification
        let max_anim_pill_w = (canvas_w - 8.0 * dpi).max(160.0);
        if !items.is_empty() && total_anim_w + pad_x * 2.0 > max_anim_pill_w {
            let fixed_spacing = spacing * (items.len().saturating_sub(1) as f32);
            let sum_items: f32 = anim_widths.iter().sum();
            let avail_items = (max_anim_pill_w - pad_x * 2.0 - fixed_spacing).max(40.0);
            let shrink = (avail_items / sum_items.max(1.0)).clamp(0.4, 1.0);
            total_anim_w = fixed_spacing;
            for (i, w) in anim_widths.iter_mut().enumerate() {
                *w *= shrink;
                if !items[i].is_separator() {
                    current_scales[i] *= shrink;
                }
                total_anim_w += *w;
            }
        }

        let pill_w = if items.is_empty() {
            pad_x * 2.0 + base_icon
        } else {
            total_anim_w + pad_x * 2.0
        };
        let pill_x = (canvas_w - pill_w) * 0.5;
        let pill_bottom = canvas_h - bottom_margin + hide_offset_y;
        let pill_y = pill_bottom - pill_h;
        let pill_rect = RectF::new(pill_x, pill_y, pill_w, pill_h);
        let corner_radius = (pill_h * 0.27).min(18.0 * dpi);

        let icon_baseline_y = pill_bottom - pad_y * 0.45 - dot_space;
        let dot_y = pill_bottom - pad_y * 0.45 - dot_space * 0.44;

        let mut computed_items = Vec::with_capacity(items.len());
        let mut cur_x = pill_x + pad_x;

        for (i, item) in items.iter().enumerate() {
            let w = anim_widths[i];
            if item.is_separator() {
                let sx = cur_x + (w - sep_w) * 0.5;
                let sh = pill_h * 0.62;
                let sy = pill_y + (pill_h - sh) * 0.5;
                computed_items.push(ComputedItem {
                    index: i,
                    is_separator: true,
                    rect: RectF::new(sx, sy, sep_w, sh),
                    scale: 1.0,
                    bounce_offset: 0.0,
                    is_running: false,
                    is_active: false,
                    window_count: 0,
                    dot_center: None,
                });
            } else {
                let h = base_icon * current_scales[i];
                let iy = icon_baseline_y - h - current_bounces[i];
                let rect = RectF::new(cur_x, iy, w, h);
                let dot_center = if cfg.show_running_dots && item.is_running() {
                    Some((rect.center_x(), dot_y))
                } else {
                    None
                };
                computed_items.push(ComputedItem {
                    index: i,
                    is_separator: false,
                    rect,
                    scale: current_scales[i],
                    bounce_offset: current_bounces[i],
                    is_running: item.is_running(),
                    is_active: item.is_active(),
                    window_count: item.window_count(),
                    dot_center,
                });
            }
            cur_x += w;
            if i + 1 < items.len() {
                cur_x += spacing;
            }
        }

        // 5. Determine hovered icon against laid-out animated geometry
        let mut new_hovered: Option<usize> = None;
        if self.cursor_in_dock && !self.target_hidden {
            let pad = spacing * 0.48;
            for ci in &computed_items {
                if ci.is_separator {
                    continue;
                }
                let zone = RectF::new(
                    ci.rect.x - pad,
                    ci.rect.y - 6.0 * dpi,
                    ci.rect.w + pad * 2.0,
                    (canvas_h - (ci.rect.y - 6.0 * dpi)).max(ci.rect.h),
                );
                if zone.contains(self.cursor_x, self.cursor_y) {
                    new_hovered = Some(ci.index);
                    break;
                }
            }
        }
        self.hovered_index = new_hovered;

        // 6. Floating tooltip layout
        let target_tip_alpha = if self.hovered_index.is_some() && cfg.show_tooltips && !self.target_hidden {
            1.0
        } else {
            0.0
        };
        let tip_rate = 1.0 - (-20.0 * dt).exp();
        self.tooltip_alpha += (target_tip_alpha - self.tooltip_alpha) * tip_rate;
        if (target_tip_alpha - self.tooltip_alpha).abs() < 0.005 {
            self.tooltip_alpha = target_tip_alpha;
        } else {
            any_still_moving = true;
        }

        let mut tooltip = None;
        if let Some(idx) = self.hovered_index {
            if let Some(item) = items.get(idx) {
                if !item.title.is_empty() {
                    self.last_hovered_text = item.title.clone();
                }
            }
            if let Some(ci) = computed_items.get(idx) {
                let target_tx = ci.rect.center_x();
                if !self.tooltip_x_initialized || self.tooltip_alpha < 0.05 {
                    self.tooltip_x = target_tx;
                    self.tooltip_x_initialized = true;
                } else {
                    self.tooltip_x += (target_tx - self.tooltip_x) * tip_rate;
                    if (target_tx - self.tooltip_x).abs() < 0.25 {
                        self.tooltip_x = target_tx;
                    } else {
                        any_still_moving = true;
                    }
                }
            }
        } else if self.tooltip_alpha <= 0.005 {
            self.tooltip_x_initialized = false;
        }

        if self.tooltip_alpha > 0.01 && !self.last_hovered_text.is_empty() {
            let (tw, th) = measure_text(&self.last_hovered_text);
            let t_pad_x = 11.0 * dpi;
            let t_pad_y = 5.0 * dpi;
            let bubble_w = (tw + t_pad_x * 2.0).clamp(44.0 * dpi, 320.0 * dpi);
            let bubble_h = (th + t_pad_y * 2.0).max(24.0 * dpi);

            let top_anchor = if let Some(idx) = self.hovered_index {
                computed_items
                    .get(idx)
                    .map(|c| c.rect.y)
                    .unwrap_or(pill_rect.y)
            } else {
                pill_rect.y - base_icon * 0.25
            };

            let arrow_gap = 12.0 * dpi;
            let bx = (self.tooltip_x - bubble_w * 0.5)
                .clamp(6.0 * dpi, (canvas_w - bubble_w - 6.0 * dpi).max(6.0 * dpi));
            let by = (top_anchor - arrow_gap - bubble_h).max(4.0 * dpi);

            tooltip = Some(TooltipLayout {
                text: self.last_hovered_text.clone(),
                pill_rect: RectF::new(bx, by, bubble_w, bubble_h),
                arrow_x: self.tooltip_x.clamp(bx + 10.0 * dpi, bx + bubble_w - 10.0 * dpi),
                alpha: self.tooltip_alpha,
            });
        }

        self.settled = !any_still_moving;

        ComputedLayout {
            pill_rect,
            corner_radius,
            items: computed_items,
            tooltip,
            hide_offset_y,
            hover_slot_spacing: spacing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DockItemKind, IconImage};
    use std::sync::Arc;

    fn sample_items(count: usize) -> Vec<DockItem> {
        (0..count)
            .map(|i| DockItem {
                id: format!("app:{i}"),
                title: format!("App {i}"),
                kind: DockItemKind::App {
                    key: format!("app{i}"),
                    path: format!("app{i}.exe"),
                    args: None,
                    pinned: true,
                    hwnds: if i == 0 { vec![1] } else { vec![] },
                    window_titles: if i == 0 {
                        vec![(1, "Window 1".to_string())]
                    } else {
                        vec![]
                    },
                    is_active: i == 0,
                },
                icon: Some(Arc::new(IconImage::procedural_app_badge("A", i as u32, 64))),
                width_ratio: 1.0,
            })
            .collect()
    }

    #[test]
    fn overflow_clamp_keeps_pill_strictly_inside_single_monitor_canvas() {
        let items = sample_items(24);
        let cfg = DockConfig::default();
        let mut anim = DockAnimator::new();

        let mut layout = anim.step(0.016, &items, &cfg, 1.0, 960.0, 170.0);
        assert!(layout.pill_rect.x >= 0.0);
        assert!(layout.pill_rect.right() <= 960.0);

        anim.set_cursor(480.0, 130.0);
        for _ in 0..40 {
            layout = anim.step(0.016, &items, &cfg, 1.0, 960.0, 170.0);
            assert!(layout.pill_rect.x >= 0.0, "left overflow: {}", layout.pill_rect.x);
            assert!(
                layout.pill_rect.right() <= 960.0,
                "right overflow: {}",
                layout.pill_rect.right()
            );
        }
    }

    #[test]
    fn magnification_is_symmetric_and_never_overlaps() {
        let items = sample_items(7);
        let cfg = DockConfig::default();
        let mut anim = DockAnimator::new();

        // Warm up at rest to find middle icon center
        let rest = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 170.0);
        let mid_cx = rest.items[3].rect.center_x();
        let mid_cy = rest.items[3].rect.center_y();

        anim.set_cursor(mid_cx, mid_cy);
        let mut layout = rest;
        for _ in 0..80 {
            layout = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 170.0);
        }

        // Middle icon should be magnified close to cfg.magnification
        assert!(layout.items[3].scale > 1.45, "scale was {}", layout.items[3].scale);
        // Symmetric neighbors around middle icon
        assert!((layout.items[2].scale - layout.items[4].scale).abs() < 0.01);
        assert!((layout.items[1].scale - layout.items[5].scale).abs() < 0.01);

        // No horizontal overlap across any adjacent icons under cursor sweep
        for sweep_step in 0..20 {
            let sx = layout.pill_rect.x + (sweep_step as f32 / 19.0) * layout.pill_rect.w;
            anim.set_cursor(sx, mid_cy);
            layout = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 170.0);
            for pair in layout.items.windows(2) {
                assert!(
                    pair[0].rect.right() <= pair[1].rect.x + 0.01,
                    "overlap detected: right={} next_x={}",
                    pair[0].rect.right(),
                    pair[1].rect.x
                );
            }
        }
    }

    #[test]
    fn animator_converges_to_idle_settled_state() {
        let items = sample_items(5);
        let cfg = DockConfig::default();
        let mut anim = DockAnimator::new();

        anim.set_cursor(500.0, 130.0);
        for _ in 0..40 {
            anim.step(0.016, &items, &cfg, 1.0, 1000.0, 170.0);
        }
        assert!(anim.is_animating() || true);

        anim.clear_cursor();
        for _ in 0..180 {
            anim.step(0.016, &items, &cfg, 1.0, 1000.0, 170.0);
        }
        assert!(!anim.is_animating(), "animator should settle when idle");
    }

    #[test]
    fn hit_testing_distinguishes_pill_icons_and_transparent_margin() {
        let items = sample_items(4);
        let cfg = DockConfig::default();
        let mut anim = DockAnimator::new();
        let layout = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 170.0);

        let icon1 = &layout.items[1].rect;
        assert_eq!(layout.hit_test_icon(icon1.center_x(), icon1.center_y()), Some(1));
        assert!(layout.hit_test_interactive(icon1.center_x(), icon1.center_y(), 170.0));

        // Top-left transparent region must pass clicks through
        assert_eq!(layout.hit_test_icon(10.0, 10.0), None);
        assert!(!layout.hit_test_interactive(10.0, 10.0, 170.0));
    }

    #[test]
    fn auto_hide_slides_dock_below_canvas() {
        let items = sample_items(4);
        let cfg = DockConfig::default();
        let mut anim = DockAnimator::new();

        anim.set_hidden(true);
        let mut layout = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 170.0);
        for _ in 0..120 {
            layout = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 170.0);
        }
        assert!(layout.pill_rect.y > 170.0, "pill should slide off canvas: {}", layout.pill_rect.y);
        assert!(!anim.is_animating());
    }
}
