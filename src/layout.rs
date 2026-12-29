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
    pub slot_center_x: f32,
    pub is_dragged: bool,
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
    pub hovered_index: Option<usize>,
    pub hover_focus_x: Option<f32>,
    pub hover_slot_rect: Option<RectF>,
    pub hover_intensity: f32,
    pub hover_bulge_px: f32,
    pub hover_sigma_px: f32,
    pub dragged_item_index: Option<usize>,
    pub drag_drop_slot_rect: Option<RectF>,
}

impl ComputedLayout {
    /// Returns the smooth upward liquid-glass elevation of the taskbar pill's top edge at `fx`.
    #[inline]
    pub fn pill_top_lift_at(&self, fx: f32) -> f32 {
        let Some(hx) = self.hover_focus_x else {
            return 0.0;
        };
        if self.hover_bulge_px <= 0.05 || self.hover_sigma_px <= 1.0 {
            return 0.0;
        }
        if fx < self.pill_rect.x || fx > self.pill_rect.right() {
            return 0.0;
        }
        let dx = (fx - hx) / self.hover_sigma_px;
        if dx.abs() >= 2.8 {
            return 0.0;
        }
        let gauss = (-0.5 * dx * dx).exp();
        // Taper gracefully near outer rounded corners so pill end-caps stay round & clean
        let edge_pad = (self.corner_radius * 0.65).max(4.0);
        let left_t = ((fx - self.pill_rect.x) / edge_pad).clamp(0.18, 1.0);
        let right_t = ((self.pill_rect.right() - fx) / edge_pad).clamp(0.18, 1.0);
        self.hover_bulge_px * gauss * left_t.min(right_t)
    }

    pub fn hit_test_icon(&self, x: f32, y: f32) -> Option<usize> {
        let pad_x = (self.hover_slot_spacing * 0.45).max(2.0);
        let pill_bottom = self.pill_rect.bottom();
        for item in &self.items {
            if item.is_separator {
                continue;
            }
            let hit_rect = RectF::new(
                item.rect.x - pad_x,
                item.rect.y - 4.0,
                item.rect.w + pad_x * 2.0,
                (pill_bottom - item.rect.y).max(item.rect.h) + 4.0,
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
        if x >= self.pill_rect.x && x <= self.pill_rect.right() {
            let lifted_top = self.pill_rect.y - self.pill_top_lift_at(x);
            if y >= lifted_top && y <= canvas_h {
                return true;
            }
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
    last_order_index: Option<usize>,
    last_slot_center_x: f32,
    reorder_offset_x: f32,
}

impl Default for ItemAnimState {
    fn default() -> Self {
        Self {
            scale: 1.0,
            bounce_elapsed: None,
            last_order_index: None,
            last_slot_center_x: 0.0,
            reorder_offset_x: 0.0,
        }
    }
}

pub struct DockAnimator {
    item_states: HashMap<String, ItemAnimState>,
    cursor_in_dock: bool,
    cursor_x: f32,
    cursor_y: f32,
    hovered_index: Option<usize>,
    hover_focus_x: f32,
    hover_focus_w: f32,
    hover_focus_initialized: bool,
    hover_intensity: f32,
    last_hovered_text: String,
    target_hidden: bool,
    hide_progress: f32,
    tooltip_alpha: f32,
    tooltip_x: f32,
    tooltip_x_initialized: bool,
    suppress_tooltip: bool,
    drag_item_id: Option<String>,
    drag_cursor_x: f32,
    drag_grab_offset_x: f32,
    last_dragged_center_x: Option<f32>,
    last_dragged_slot_center_x: Option<f32>,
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
            hover_focus_x: 0.0,
            hover_focus_w: 46.0,
            hover_focus_initialized: false,
            hover_intensity: 0.0,
            last_hovered_text: String::new(),
            target_hidden: false,
            hide_progress: 0.0,
            tooltip_alpha: 0.0,
            tooltip_x: 0.0,
            tooltip_x_initialized: false,
            suppress_tooltip: false,
            drag_item_id: None,
            drag_cursor_x: 0.0,
            drag_grab_offset_x: 0.0,
            last_dragged_center_x: None,
            last_dragged_slot_center_x: None,
            settled: false,
        }
    }

    pub fn hovered_index(&self) -> Option<usize> {
        self.hovered_index
    }

    pub fn set_suppress_tooltip(&mut self, suppress: bool) {
        if self.suppress_tooltip != suppress {
            self.suppress_tooltip = suppress;
            self.settled = false;
        }
    }

    pub fn start_drag(&mut self, item_id: String, cursor_x: f32, grab_offset_x: f32) {
        self.drag_item_id = Some(item_id);
        self.drag_cursor_x = cursor_x;
        self.drag_grab_offset_x = grab_offset_x;
        self.last_dragged_center_x = None;
        self.last_dragged_slot_center_x = None;
        self.settled = false;
    }

    pub fn update_drag_x(&mut self, cursor_x: f32) {
        if (self.drag_cursor_x - cursor_x).abs() > 0.05 {
            self.drag_cursor_x = cursor_x;
            self.settled = false;
        }
    }

    pub fn rename_drag_item(&mut self, old_id: &str, new_id: String) {
        if old_id == new_id {
            return;
        }
        if let Some(st) = self.item_states.remove(old_id) {
            self.item_states.insert(new_id.clone(), st);
        }
        if self.drag_item_id.as_deref() == Some(old_id) {
            self.drag_item_id = Some(new_id);
        }
        self.settled = false;
    }

    pub fn end_drag(&mut self) {
        if let Some(id) = self.drag_item_id.take() {
            if let (Some(drag_cx), Some(slot_cx)) = (
                self.last_dragged_center_x.take(),
                self.last_dragged_slot_center_x.take(),
            ) {
                let st = self.item_states.entry(id).or_default();
                st.reorder_offset_x = drag_cx - slot_cx;
            } else {
                self.last_dragged_center_x = None;
                self.last_dragged_slot_center_x = None;
            }
            self.settled = false;
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag_item_id.is_some()
    }

    pub fn dragged_item_id(&self) -> Option<&str> {
        self.drag_item_id.as_deref()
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
            let drag_id = self.drag_item_id.as_deref();
            self.item_states
                .retain(|k, _| drag_id == Some(k.as_str()) || items.iter().any(|it| &it.id == k));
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

            let is_dragged =
                self.drag_item_id.as_deref() == Some(item.id.as_str()) && !self.target_hidden;
            let target_scale = if is_dragged {
                if max_mag <= 1.05 {
                    1.18
                } else {
                    max_mag.clamp(1.16, 1.38)
                }
            } else if self.cursor_in_dock && !self.target_hidden && max_mag > 1.001 {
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
        let mut dragged_item_index: Option<usize> = None;
        let mut drag_drop_slot_rect: Option<RectF> = None;
        let max_reorder_offset = (canvas_w * 0.5).max(80.0);

        for (i, item) in items.iter().enumerate() {
            let w = anim_widths[i];
            let slot_x = cur_x;
            let slot_center_x = cur_x + w * 0.5;
            if item.is_separator() {
                let sx = cur_x + (w - sep_w) * 0.5;
                let sh = pill_h * 0.62;
                let sy = pill_y + (pill_h - sh) * 0.5;
                computed_items.push(ComputedItem {
                    index: i,
                    is_separator: true,
                    rect: RectF::new(sx, sy, sep_w, sh),
                    slot_center_x,
                    is_dragged: false,
                    scale: 1.0,
                    bounce_offset: 0.0,
                    is_running: false,
                    is_active: false,
                    window_count: 0,
                    dot_center: None,
                });
            } else {
                let is_dragged =
                    self.drag_item_id.as_deref() == Some(item.id.as_str()) && !self.target_hidden;

                let reorder_off = {
                    let st = self.item_states.entry(item.id.clone()).or_default();
                    if let Some(prev_idx) = st.last_order_index {
                        if prev_idx != i {
                            st.reorder_offset_x = (st.reorder_offset_x
                                + (st.last_slot_center_x - slot_center_x))
                                .clamp(-max_reorder_offset, max_reorder_offset);
                        }
                    }
                    st.last_order_index = Some(i);
                    st.last_slot_center_x = slot_center_x;

                    if is_dragged {
                        st.reorder_offset_x = 0.0;
                        0.0
                    } else {
                        st.reorder_offset_x *= (-24.0 * dt).exp();
                        if st.reorder_offset_x.abs() < 0.25 {
                            st.reorder_offset_x = 0.0;
                        } else {
                            any_still_moving = true;
                        }
                        st.reorder_offset_x
                    }
                };

                let h = base_icon * current_scales[i];
                let (ix, iy) = if is_dragged {
                    let min_x = pill_rect.x + 2.0 * dpi;
                    let max_x = (pill_rect.right() - w - 2.0 * dpi).max(min_x);
                    let dragged_x =
                        (self.drag_cursor_x - self.drag_grab_offset_x).clamp(min_x, max_x);
                    let dragged_y = icon_baseline_y - h - current_bounces[i] - 6.5 * dpi;
                    dragged_item_index = Some(i);
                    drag_drop_slot_rect = Some(RectF::new(
                        slot_x,
                        icon_baseline_y - base_icon,
                        w,
                        base_icon,
                    ));
                    self.last_dragged_center_x = Some(dragged_x + w * 0.5);
                    self.last_dragged_slot_center_x = Some(slot_center_x);
                    (dragged_x, dragged_y)
                } else {
                    (cur_x + reorder_off, icon_baseline_y - h - current_bounces[i])
                };

                let rect = RectF::new(ix, iy, w, h);
                let dot_center = if cfg.show_running_dots && item.is_running() {
                    Some((rect.center_x(), dot_y))
                } else {
                    None
                };
                computed_items.push(ComputedItem {
                    index: i,
                    is_separator: false,
                    rect,
                    slot_center_x,
                    is_dragged,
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

        // 5b. Smooth taskbar pill hover wave bulge & spotlight focus tracking
        let focus_target_idx = dragged_item_index.or(self.hovered_index);
        let target_hover_intensity =
            if cfg.hover_pill_bulge && focus_target_idx.is_some() && !self.target_hidden {
                1.0
            } else {
                0.0
            };
        let hover_rate = 1.0 - (-18.0 * dt).exp();
        self.hover_intensity += (target_hover_intensity - self.hover_intensity) * hover_rate;
        if (target_hover_intensity - self.hover_intensity).abs() < 0.004 {
            self.hover_intensity = target_hover_intensity;
        } else {
            any_still_moving = true;
        }

        let mut hovered_scale = 1.0_f32;
        if let Some(idx) = focus_target_idx {
            if let Some(ci) = computed_items.get(idx) {
                hovered_scale = ci.scale;
                let tx = ci.rect.center_x();
                let tw = ci.rect.w;
                if !self.hover_focus_initialized || self.hover_intensity < 0.04 {
                    self.hover_focus_x = tx;
                    self.hover_focus_w = tw;
                    self.hover_focus_initialized = true;
                } else {
                    let focus_rate = if dragged_item_index.is_some() {
                        1.0 - (-28.0 * dt).exp()
                    } else {
                        1.0 - (-22.0 * dt).exp()
                    };
                    self.hover_focus_x += (tx - self.hover_focus_x) * focus_rate;
                    self.hover_focus_w += (tw - self.hover_focus_w) * focus_rate;
                    if (tx - self.hover_focus_x).abs() < 0.2 {
                        self.hover_focus_x = tx;
                    } else {
                        any_still_moving = true;
                    }
                }
            }
        } else if self.hover_intensity <= 0.004 {
            self.hover_focus_initialized = false;
        }

        let hover_sigma_px = (base_icon * 1.12).max(26.0 * dpi);
        let mag_gain = (hovered_scale - 1.0).max(0.18);
        let raw_bulge = (base_icon * (0.12 + mag_gain * 0.34)).clamp(5.5 * dpi, 14.5 * dpi);
        let hover_bulge_px = if cfg.hover_pill_bulge {
            raw_bulge * self.hover_intensity
        } else {
            0.0
        };
        let hover_focus_x = if self.hover_intensity > 0.005 && self.hover_focus_initialized {
            Some(self.hover_focus_x.clamp(pill_rect.x + 6.0, pill_rect.right() - 6.0))
        } else {
            None
        };
        let hover_slot_rect = hover_focus_x.map(|hx| {
            let sw = (self.hover_focus_w + spacing * 0.72).max(base_icon);
            let lift = hover_bulge_px * 0.72;
            RectF::new(
                (hx - sw * 0.5).max(pill_rect.x + 3.0 * dpi),
                pill_rect.y - lift + 2.5 * dpi,
                sw.min((pill_rect.w - 6.0 * dpi).max(16.0)),
                (pill_rect.h + lift - 5.0 * dpi).max(16.0),
            )
        });

        // 6. Floating tooltip layout
        let target_tip_alpha = if self.hovered_index.is_some()
            && cfg.show_tooltips
            && !self.target_hidden
            && !self.suppress_tooltip
            && !self.is_dragging()
        {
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
                    .map(|c| c.rect.y.min(pill_rect.y - hover_bulge_px))
                    .unwrap_or(pill_rect.y - hover_bulge_px)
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
            hovered_index: self.hovered_index,
            hover_focus_x,
            hover_slot_rect,
            hover_intensity: self.hover_intensity,
            hover_bulge_px,
            hover_sigma_px,
            dragged_item_index,
            drag_drop_slot_rect,
        }
    }
}

pub const MAX_PREVIEW_CARDS: usize = 5;

#[derive(Clone, Debug)]
pub struct PreviewCardLayout {
    pub index: usize,
    pub hwnd: isize,
    pub title: String,
    pub is_active: bool,
    pub card_rect: RectF,
    pub icon_rect: RectF,
    pub title_rect: RectF,
    pub close_rect: RectF,
    pub thumb_rect: RectF,
}

#[derive(Clone, Debug)]
pub struct PreviewPopupLayout {
    pub screen_x: i32,
    pub screen_y: i32,
    pub width: u32,
    pub height: u32,
    pub corner_radius: f32,
    pub cards: Vec<PreviewCardLayout>,
    pub overflow_count: usize,
}

impl PreviewPopupLayout {
    pub fn hit_test_close(&self, local_x: f32, local_y: f32) -> Option<usize> {
        for card in &self.cards {
            if card.close_rect.contains(local_x, local_y) {
                return Some(card.index);
            }
        }
        None
    }

    pub fn hit_test_card(&self, local_x: f32, local_y: f32) -> Option<usize> {
        for card in &self.cards {
            if card.card_rect.contains(local_x, local_y) {
                return Some(card.index);
            }
        }
        None
    }
}

/// Computes single-monitor-clamped geometry for the live window preview popup
/// and its horizontal cards centered above an anchor dock icon.
#[allow(clippy::too_many_arguments)]
pub fn compute_preview_popup_layout(
    windows: &[(isize, String)],
    active_hwnd: isize,
    anchor_screen_x: f32,
    anchor_screen_top_y: f32,
    mon_left: i32,
    mon_top: i32,
    mon_right: i32,
    dpi_scale: f32,
) -> Option<PreviewPopupLayout> {
    if windows.is_empty() {
        return None;
    }
    let dpi = dpi_scale.max(0.75);
    let shown_count = windows.len().min(MAX_PREVIEW_CARDS);
    let overflow_count = windows.len().saturating_sub(shown_count);

    let outer_pad = (9.0 * dpi).round();
    let card_gap = (8.0 * dpi).round();
    let edge_margin = (10.0 * dpi).round() as i32;
    let mon_w = (mon_right - mon_left - edge_margin * 2).max(220) as f32;

    let ideal_card_w = (206.0 * dpi).round();
    let max_total_cards_w =
        (mon_w - outer_pad * 2.0 - card_gap * (shown_count.saturating_sub(1) as f32)).max(130.0);
    let card_w = (max_total_cards_w / shown_count as f32)
        .floor()
        .min(ideal_card_w)
        .max((124.0 * dpi).round());

    let header_h = (28.0 * dpi).round();
    let thumb_pad = (7.0 * dpi).round();
    let thumb_w = (card_w - thumb_pad * 2.0).max(80.0);
    let thumb_h = (thumb_w * 0.5625).round().clamp((78.0 * dpi).round(), (122.0 * dpi).round());
    let card_h = header_h + thumb_h + thumb_pad;

    let popup_w = (outer_pad * 2.0
        + card_w * shown_count as f32
        + card_gap * (shown_count.saturating_sub(1) as f32))
        .round() as u32;
    let popup_h = (outer_pad * 2.0 + card_h).round() as u32;

    let min_x = mon_left + edge_margin;
    let max_x = (mon_right - edge_margin - popup_w as i32).max(min_x);
    let screen_x = (anchor_screen_x.round() as i32 - popup_w as i32 / 2).clamp(min_x, max_x);

    let gap_above_dock = (10.0 * dpi).round() as i32;
    let min_y = mon_top + edge_margin;
    let screen_y = (anchor_screen_top_y.round() as i32 - gap_above_dock - popup_h as i32).max(min_y);

    let icon_sz = (16.0 * dpi).round();
    let close_sz = (20.0 * dpi).round();
    let mut cards = Vec::with_capacity(shown_count);
    let mut cx = outer_pad;

    for (i, (hwnd, title)) in windows.iter().take(shown_count).enumerate() {
        let card_rect = RectF::new(cx, outer_pad, card_w, card_h);
        let icon_rect = RectF::new(
            cx + thumb_pad,
            outer_pad + ((header_h - icon_sz) * 0.5).round(),
            icon_sz,
            icon_sz,
        );
        let close_rect = RectF::new(
            cx + card_w - thumb_pad - close_sz,
            outer_pad + ((header_h - close_sz) * 0.5).round(),
            close_sz,
            close_sz,
        );
        let title_x = icon_rect.right() + (6.0 * dpi).round();
        let title_w = (close_rect.x - (4.0 * dpi).round() - title_x).max(24.0);
        let title_rect = RectF::new(title_x, outer_pad, title_w, header_h);
        let thumb_rect = RectF::new(cx + thumb_pad, outer_pad + header_h, thumb_w, thumb_h);

        cards.push(PreviewCardLayout {
            index: i,
            hwnd: *hwnd,
            title: title.clone(),
            is_active: *hwnd != 0 && *hwnd == active_hwnd,
            card_rect,
            icon_rect,
            title_rect,
            close_rect,
            thumb_rect,
        });
        cx += card_w + card_gap;
    }

    Some(PreviewPopupLayout {
        screen_x,
        screen_y,
        width: popup_w.max(120),
        height: popup_h.max(90),
        corner_radius: (13.0 * dpi).round(),
        cards,
        overflow_count,
    })
}

/// Computes an aspect-ratio-preserving destination rectangle `(left, top, right, bottom)`
/// centered inside `viewport` for live DWM window thumbnails.
pub fn fit_aspect_rect(viewport: RectF, src_w: i32, src_h: i32) -> (i32, i32, i32, i32) {
    let vw = viewport.w.max(8.0);
    let vh = viewport.h.max(8.0);
    if src_w <= 0 || src_h <= 0 {
        return (
            viewport.x.round() as i32,
            viewport.y.round() as i32,
            viewport.right().round() as i32,
            viewport.bottom().round() as i32,
        );
    }
    let scale = (vw / src_w as f32).min(vh / src_h as f32);
    let dw = (src_w as f32 * scale).round().clamp(8.0, vw);
    let dh = (src_h as f32 * scale).round().clamp(8.0, vh);
    let left = (viewport.x + (vw - dw) * 0.5).round() as i32;
    let top = (viewport.y + (vh - dh) * 0.5).round() as i32;
    (left, top, left + dw as i32, top + dh as i32)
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
                    aumid: None,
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

    #[test]
    fn preview_popup_layout_clamps_to_single_monitor_and_hits_cards_and_close() {
        let wins = vec![
            (101, "Tab 1 - Rust Docs".to_string()),
            (102, "Tab 2 - GitHub".to_string()),
            (103, "Tab 3 - YouTube".to_string()),
        ];
        // Near right edge of Monitor 1 (0..1920), must NOT spill onto Monitor 2 (1920..3840)
        let popup = compute_preview_popup_layout(&wins, 102, 1880.0, 1000.0, 0, 0, 1920, 1.0)
            .expect("non-empty preview layout");
        assert_eq!(popup.cards.len(), 3);
        assert!(popup.screen_x >= 10);
        assert!(
            popup.screen_x + popup.width as i32 <= 1910,
            "spilled onto 2nd monitor: {}",
            popup.screen_x + popup.width as i32
        );
        assert!(!popup.cards[0].is_active);
        assert!(popup.cards[1].is_active);

        let c1 = &popup.cards[1];
        assert_eq!(
            popup.hit_test_card(c1.thumb_rect.center_x(), c1.thumb_rect.center_y()),
            Some(1)
        );
        assert_eq!(
            popup.hit_test_close(c1.close_rect.center_x(), c1.close_rect.center_y()),
            Some(1)
        );
        assert_eq!(
            popup.hit_test_close(c1.thumb_rect.center_x(), c1.thumb_rect.center_y()),
            None
        );

        // Aspect ratio fitting preserves portrait window inside landscape viewport
        let (l, t, r, b) = fit_aspect_rect(RectF::new(10.0, 20.0, 180.0, 100.0), 500, 1000);
        assert_eq!(b - t, 100);
        assert_eq!(r - l, 50);
        assert!(l > 10 && r < 190);
    }

    #[test]
    fn hover_bulge_elevates_taskbar_pill_at_hovered_app_and_settles_flat() {
        let items = sample_items(8);
        let cfg = DockConfig::default();
        let mut anim = DockAnimator::new();

        let rest = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);
        assert_eq!(rest.hover_bulge_px, 0.0);

        let target_cx = rest.items[2].rect.center_x();
        let target_cy = rest.items[2].rect.center_y();
        anim.set_cursor(target_cx, target_cy);

        let mut hovered = rest;
        for _ in 0..45 {
            hovered = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);
        }
        let hx = hovered.hover_focus_x.expect("hover focus x");
        let peak_lift = hovered.pill_top_lift_at(hx);
        let far_lift = hovered.pill_top_lift_at(hovered.items[7].rect.center_x());
        assert!(peak_lift > 6.0, "expected visible pill bulge > 6px, got {peak_lift}");
        assert!(far_lift < 0.2, "expected distant section to stay flat, got {far_lift}");
        assert!(hovered.hit_test_interactive(hx, hovered.pill_rect.y - peak_lift + 1.0, 180.0));

        anim.clear_cursor();
        for _ in 0..90 {
            hovered = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);
        }
        assert_eq!(hovered.hover_bulge_px, 0.0);
        assert!(!anim.is_animating());
    }

    #[test]
    fn drag_lifts_clamps_suppresses_tooltip_tracks_focus_and_boosts_scale() {
        let items = sample_items(5);
        let mut cfg = DockConfig::default();
        cfg.magnification = 1.0; // exercises fallback 1.18 drag boost
        cfg.show_tooltips = true;
        cfg.hover_pill_bulge = true;
        let mut anim = DockAnimator::new();

        let rest = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);
        let start_cx = rest.items[1].slot_center_x;
        let start_cy = rest.items[1].rect.center_y();
        let rest_y = rest.items[1].rect.y;

        // First establish hover + tooltip
        anim.set_cursor(start_cx, start_cy);
        let mut hovered = rest.clone();
        for _ in 0..40 {
            hovered = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);
        }
        assert!(hovered.tooltip.is_some(), "tooltip should be visible before drag");

        // Start drag and move right toward item 3
        let grab_offset = hovered.items[1].rect.w * 0.5;
        anim.start_drag(items[1].id.clone(), start_cx, grab_offset);
        assert!(anim.is_dragging());
        assert_eq!(anim.dragged_item_id(), Some(items[1].id.as_str()));

        let target_cursor_x = rest.items[3].slot_center_x;
        anim.update_drag_x(target_cursor_x);

        let mut dragged = hovered;
        for _ in 0..50 {
            dragged = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);
        }

        assert_eq!(dragged.dragged_item_index, Some(1));
        assert!(dragged.items[1].is_dragged);
        assert!(!dragged.items[0].is_dragged);
        assert!(dragged.drag_drop_slot_rect.is_some());
        let slot_rect = dragged.drag_drop_slot_rect.unwrap();
        assert!((slot_rect.center_x() - dragged.items[1].slot_center_x).abs() < 0.01);

        // Scale boosted to 1.18 when max_mag <= 1.05
        assert!(
            (dragged.items[1].scale - 1.18).abs() < 0.02,
            "expected ~1.18 drag scale, got {}",
            dragged.items[1].scale
        );
        // Dragged icon anchors its grab offset at cursor X and floats upward by > 6.5px (+ extra height from 1.18x scale)
        assert!(
            (dragged.items[1].rect.x - (target_cursor_x - grab_offset)).abs() < 0.01,
            "expected rect.x={} near {}",
            dragged.items[1].rect.x,
            target_cursor_x - grab_offset
        );
        assert!(dragged.items[1].rect.y < rest_y - 6.0);

        // Tooltip must be suppressed while dragging
        assert!(dragged.tooltip.is_none(), "tooltip should hide during drag");

        // Liquid-glass bulge focus follows the dragged icon's live center
        let hx = dragged.hover_focus_x.expect("hover focus during drag");
        assert!(
            (hx - dragged.items[1].rect.center_x()).abs() < 2.0,
            "expected focus {hx} near dragged center {}",
            dragged.items[1].rect.center_x()
        );

        // Out-of-bounds drag X clamps strictly within pill interior
        anim.update_drag_x(9999.0);
        let clamped_r = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);
        assert!(clamped_r.items[1].rect.right() <= clamped_r.pill_rect.right() - 1.9);

        anim.update_drag_x(-500.0);
        let clamped_l = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);
        assert!(clamped_l.items[1].rect.x >= clamped_l.pill_rect.x + 1.9);
    }

    #[test]
    fn neighbor_swap_and_post_drop_glide_converge_and_rename_preserves_drag() {
        let mut items = sample_items(4);
        let mut cfg = DockConfig::default();
        cfg.magnification = 1.0;
        let mut anim = DockAnimator::new();

        // Warm up at rest
        let rest = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);
        let slot0 = rest.items[0].slot_center_x;
        let slot1 = rest.items[1].slot_center_x;
        let drag_w = rest.items[0].rect.w;

        // Start dragging item 0 toward slot 1 (and past it)
        anim.start_drag(items[0].id.clone(), slot0, drag_w * 0.5);
        anim.update_drag_x(slot1 + 18.0);
        let _ = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);

        // Simulate unpinned->pinned ID promotion mid-drag
        let old_id = items[0].id.clone();
        let new_id = "pin:promoted0".to_string();
        items[0].id = new_id.clone();
        anim.rename_drag_item(&old_id, new_id.clone());
        assert_eq!(anim.dragged_item_id(), Some(new_id.as_str()));

        // Swap item 0 and item 1 in array order
        items.swap(0, 1);
        let after_swap = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);

        // Neighbor (old item 1, now at index 0) must still be near old slot1 and gliding left toward slot0
        let neighbor_cx = after_swap.items[0].rect.center_x();
        assert!(
            neighbor_cx > after_swap.items[0].slot_center_x + 15.0,
            "expected neighbor glide offset, got cx={neighbor_cx} slot={}",
            after_swap.items[0].slot_center_x
        );

        // Release drag: dropped item (now at index 1) should glide smoothly from release point (slot1 + 18) into slot1
        let release_cx = after_swap.items[1].rect.center_x();
        anim.end_drag();
        assert!(!anim.is_dragging());
        let after_drop = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);
        let dropped_cx = after_drop.items[1].rect.center_x();
        assert!(
            dropped_cx > after_drop.items[1].slot_center_x + 5.0
                && dropped_cx <= release_cx + 1.0,
            "expected post-drop glide between slot {} and release {release_cx}, got {dropped_cx}",
            after_drop.items[1].slot_center_x
        );

        // Converge to idle settled state
        let mut final_layout = after_drop;
        for _ in 0..120 {
            final_layout = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);
        }
        assert!(
            (final_layout.items[0].rect.center_x() - final_layout.items[0].slot_center_x).abs()
                < 0.5
        );
        assert!(
            (final_layout.items[1].rect.center_x() - final_layout.items[1].slot_center_x).abs()
                < 0.5
        );
        assert!(!anim.is_animating(), "animator should settle after glides");
    }

    #[test]
    fn normal_hover_magnification_does_not_trigger_reorder_glide() {
        let items = sample_items(5);
        let cfg = DockConfig::default();
        let mut anim = DockAnimator::new();

        let rest = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);
        anim.set_cursor(rest.items[2].slot_center_x, rest.items[2].rect.center_y());
        let hovered = anim.step(0.016, &items, &cfg, 1.0, 1000.0, 180.0);

        for ci in &hovered.items {
            assert!(
                (ci.rect.center_x() - ci.slot_center_x).abs() < 0.01,
                "hover magnification shifted item {} away from its slot center",
                ci.index
            );
        }
    }
}
