use crate::layout::RectF;
use crate::media::{MediaIslandConfig, MediaIslandPlacement, MediaIslandSide};
use std::f32::consts::PI;

#[derive(Clone, Copy, Debug)]
pub struct IslandDockAnchor {
    pub mon_left: i32,
    pub mon_top: i32,
    pub mon_right: i32,
    pub mon_bottom: i32,
    pub work_top: i32,
    pub work_bottom: i32,
    pub dpi_scale: f32,
    pub dock_pill_screen_x: f32,
    pub dock_pill_screen_y: f32,
    pub dock_pill_w: f32,
    pub dock_pill_h: f32,
    pub dock_hide_offset_y: f32,
    pub dock_corner_radius: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IslandHitZone {
    None,
    ShellBody,
    AlbumArt,
    TogglePlacement,
    ToggleExpand,
    Like,
    TranslateToggle,
    Shuffle,
    Prev,
    PlayPause,
    Next,
    Repeat,
    SeekBar,
    LyricsViewport,
    ResumeAutoScroll,
    LyricLine(usize),
    VolumeDown,
    VolumeMute,
    VolumeTrack,
    VolumeUp,
}

#[derive(Clone, Debug)]
pub struct ComputedIslandLayout {
    pub screen_x: f32,
    pub screen_y: f32,
    pub canvas_w: u32,
    pub canvas_h: u32,
    pub shell_rect: RectF,
    pub corner_radius: f32,
    pub expand_t: f32,
    pub effective_placement: MediaIslandPlacement,
    pub effective_side: MediaIslandSide,
    pub visibility_alpha: f32,
    pub album_rect: RectF,
    pub eq_rect: RectF,
    pub toggle_place_rect: RectF,
    pub like_rect: RectF,
    pub collapse_rect: RectF,
    pub title_rect: RectF,
    pub artist_rect: RectF,
    pub badge_rect: RectF,
    pub lyrics_box_rect: RectF,
    pub lyric_row_rects: [RectF; 3],
    pub resume_scroll_rect: RectF,
    pub resume_scroll_active: bool,
    pub seek_track_rect: RectF,
    pub seek_hit_rect: RectF,
    pub elapsed_rect: RectF,
    pub duration_rect: RectF,
    pub translate_rect: RectF,
    pub shuffle_rect: RectF,
    pub prev_rect: RectF,
    pub play_pause_rect: RectF,
    pub next_rect: RectF,
    pub repeat_rect: RectF,
    pub vol_bar_rect: RectF,
    pub vol_minus_rect: RectF,
    pub vol_track_rect: RectF,
    pub vol_knob_rect: RectF,
    pub vol_plus_rect: RectF,
    pub hovered_zone: IslandHitZone,
}

impl ComputedIslandLayout {
    pub fn hit_test(&self, lx: f32, ly: f32) -> IslandHitZone {
        if self.visibility_alpha <= 0.01 {
            return IslandHitZone::None;
        }

        // Rounded-box shell containment check so corners stay click-through.
        if !point_in_rounded_rect(lx, ly, self.shell_rect, self.corner_radius) {
            return IslandHitZone::None;
        }

        if self.expand_t < 0.35 {
            if self.toggle_place_rect.w > 1.0 && self.toggle_place_rect.contains(lx, ly) {
                return IslandHitZone::TogglePlacement;
            }
            if self.album_rect.w > 1.0 && self.album_rect.contains(lx, ly) {
                return IslandHitZone::AlbumArt;
            }
            return IslandHitZone::ShellBody;
        }

        // Expanded card hit regions (most specific interactive targets first).
        if self.collapse_rect.w > 1.0 && self.collapse_rect.contains(lx, ly) {
            return IslandHitZone::ToggleExpand;
        }
        if self.toggle_place_rect.w > 1.0 && self.toggle_place_rect.contains(lx, ly) {
            return IslandHitZone::TogglePlacement;
        }
        if self.like_rect.w > 1.0 && self.like_rect.contains(lx, ly) {
            return IslandHitZone::Like;
        }
        if self.album_rect.w > 1.0 && self.album_rect.contains(lx, ly) {
            return IslandHitZone::AlbumArt;
        }
        if self.seek_hit_rect.w > 1.0 && self.seek_hit_rect.contains(lx, ly) {
            return IslandHitZone::SeekBar;
        }
        if self.translate_rect.w > 1.0 && self.translate_rect.contains(lx, ly) {
            return IslandHitZone::TranslateToggle;
        }
        if self.play_pause_rect.w > 1.0 && self.play_pause_rect.contains(lx, ly) {
            return IslandHitZone::PlayPause;
        }
        if self.prev_rect.w > 1.0 && self.prev_rect.contains(lx, ly) {
            return IslandHitZone::Prev;
        }
        if self.next_rect.w > 1.0 && self.next_rect.contains(lx, ly) {
            return IslandHitZone::Next;
        }
        if self.shuffle_rect.w > 1.0 && self.shuffle_rect.contains(lx, ly) {
            return IslandHitZone::Shuffle;
        }
        if self.repeat_rect.w > 1.0 && self.repeat_rect.contains(lx, ly) {
            return IslandHitZone::Repeat;
        }
        if self.vol_minus_rect.w > 1.0 && self.vol_minus_rect.contains(lx, ly) {
            return IslandHitZone::VolumeDown;
        }
        if self.vol_plus_rect.w > 1.0 && self.vol_plus_rect.contains(lx, ly) {
            return IslandHitZone::VolumeUp;
        }
        if self.vol_knob_rect.w > 1.0 && self.vol_knob_rect.contains(lx, ly) {
            return IslandHitZone::VolumeMute;
        }
        if self.vol_track_rect.w > 1.0 && self.vol_track_rect.contains(lx, ly) {
            return IslandHitZone::VolumeTrack;
        }
        if self.lyrics_box_rect.h > 8.0 && self.lyrics_box_rect.contains(lx, ly) {
            if self.resume_scroll_active
                && self.resume_scroll_rect.w > 1.0
                && self.resume_scroll_rect.contains(lx, ly)
            {
                return IslandHitZone::ResumeAutoScroll;
            }
            for (idx, row) in self.lyric_row_rects.iter().enumerate() {
                if row.h > 1.0 && row.contains(lx, ly) {
                    return IslandHitZone::LyricLine(idx);
                }
            }
            return IslandHitZone::LyricsViewport;
        }

        IslandHitZone::ShellBody
    }

    pub fn is_over_lyrics(&self, lx: f32, ly: f32) -> bool {
        self.expand_t >= 0.35
            && self.lyrics_box_rect.h > 8.0
            && self.lyrics_box_rect.contains(lx, ly)
    }

    pub fn is_over_volume(&self, lx: f32, ly: f32) -> bool {
        self.expand_t >= 0.35 && self.vol_bar_rect.h > 4.0 && self.vol_bar_rect.contains(lx, ly)
    }

    pub fn seek_ratio_at(&self, lx: f32) -> f32 {
        let w = self.seek_track_rect.w.max(1.0);
        ((lx - self.seek_track_rect.x) / w).clamp(0.0, 1.0)
    }

    pub fn volume_ratio_at(&self, lx: f32) -> f32 {
        let pad = self.vol_track_rect.h * 0.21;
        let usable = (self.vol_track_rect.w - pad * 2.0).max(1.0);
        ((lx - (self.vol_track_rect.x + pad)) / usable).clamp(0.0, 1.0)
    }
}

pub struct IslandAnimator {
    target_expanded: bool,
    expand_t: f32,
    expand_progress: f32,
    hovered: bool,
    hovered_zone: IslandHitZone,
    target_visible: bool,
    visibility_alpha: f32,
    resume_scroll_visible: bool,
    badge_width_dip: f32,
    initialized: bool,
    cur_shell_x: f32,
    cur_shell_y: f32,
    cur_shell_w: f32,
    cur_shell_h: f32,
    cur_radius: f32,
    eq_phase: f32,
    settled: bool,
}

impl Default for IslandAnimator {
    fn default() -> Self {
        Self::new()
    }
}

impl IslandAnimator {
    pub fn new() -> Self {
        Self {
            target_expanded: false,
            expand_t: 0.0,
            expand_progress: 0.0,
            hovered: false,
            hovered_zone: IslandHitZone::None,
            target_visible: true,
            visibility_alpha: 1.0,
            resume_scroll_visible: false,
            badge_width_dip: 54.0,
            initialized: false,
            cur_shell_x: 0.0,
            cur_shell_y: 0.0,
            cur_shell_w: 204.0,
            cur_shell_h: 38.0,
            cur_radius: 19.0,
            eq_phase: 0.0,
            settled: true,
        }
    }

    pub fn set_resume_scroll_visible(&mut self, visible: bool) {
        self.resume_scroll_visible = visible;
    }

    pub fn set_badge_width_dip(&mut self, width_dip: f32) {
        self.badge_width_dip = width_dip.clamp(44.0, 118.0);
    }

    pub fn set_expanded(&mut self, expanded: bool) {
        if self.target_expanded != expanded {
            self.target_expanded = expanded;
            self.settled = false;
        }
    }

    pub fn is_expanded(&self) -> bool {
        self.target_expanded
    }

    pub fn set_hovered(&mut self, hovered: bool) {
        if self.hovered != hovered {
            self.hovered = hovered;
            if !hovered {
                self.hovered_zone = IslandHitZone::None;
            }
            self.settled = false;
        }
    }

    pub fn set_hovered_zone(&mut self, zone: IslandHitZone) {
        self.hovered_zone = zone;
    }

    pub fn set_visibility_target(&mut self, visible: bool) {
        if self.target_visible != visible {
            self.target_visible = visible;
            self.settled = false;
        }
    }

    pub fn set_shell_origin(&mut self, shell_x: f32, shell_y: f32) {
        self.cur_shell_x = shell_x;
        self.cur_shell_y = shell_y;
        self.initialized = true;
        self.settled = false;
    }

    pub fn snap_from_drag(
        &self,
        drop_center_x: f32,
        drop_center_y: f32,
        anchor: &IslandDockAnchor,
    ) -> (MediaIslandPlacement, MediaIslandSide) {
        let mon_top = anchor.mon_top as f32;
        let mon_bottom = anchor.mon_bottom as f32;
        let mon_h = (mon_bottom - mon_top).max(1.0);
        let dock_cx = if anchor.dock_pill_w > 1.0 {
            anchor.dock_pill_screen_x + anchor.dock_pill_w * 0.5
        } else {
            (anchor.mon_left as f32 + anchor.mon_right as f32) * 0.5
        };

        let side = if drop_center_x < dock_cx {
            MediaIslandSide::Left
        } else {
            MediaIslandSide::Right
        };

        if drop_center_y < mon_top + mon_h * 0.48 {
            (MediaIslandPlacement::TopCenter, side)
        } else {
            (MediaIslandPlacement::DockAdjacent, side)
        }
    }

    pub fn is_animating(&self) -> bool {
        !self.settled
    }

    pub fn eq_phase(&self) -> f32 {
        self.eq_phase
    }

    pub fn step(
        &mut self,
        dt: f32,
        anchor: &IslandDockAnchor,
        cfg: &MediaIslandConfig,
        has_lyrics: bool,
        is_playing: bool,
    ) -> ComputedIslandLayout {
        let dt = dt.clamp(0.0, 0.08);
        let dpi = anchor.dpi_scale.max(0.5);

        if is_playing {
            self.eq_phase = (self.eq_phase + dt * 4.2) % (1000.0 * PI);
        }

        // Advance expand_progress (linear 0..1) and derive BackEase-styled expand_t.
        let expand_goal = if self.target_expanded { 1.0 } else { 0.0 };
        let expand_duration = if self.target_expanded { 0.30 } else { 0.23 };
        if dt > 0.0 {
            let step_dir = if expand_goal > self.expand_progress {
                1.0
            } else if expand_goal < self.expand_progress {
                -1.0
            } else {
                0.0
            };
            if step_dir != 0.0 {
                self.expand_progress =
                    (self.expand_progress + step_dir * (dt / expand_duration)).clamp(0.0, 1.0);
                if (self.expand_progress - expand_goal).abs() < 0.002 {
                    self.expand_progress = expand_goal;
                }
            }
        }
        let morph_scale_t = if self.target_expanded {
            ease_out_back(self.expand_progress, 0.16)
        } else {
            ease_in_out_cubic(self.expand_progress)
        };
        self.expand_t = ease_in_out_cubic(self.expand_progress).clamp(0.0, 1.0);

        // Visibility fade.
        let vis_goal = if self.target_visible && cfg.enabled {
            1.0
        } else {
            0.0
        };
        if !self.initialized {
            self.visibility_alpha = vis_goal;
        } else if dt > 0.0 {
            let vis_k = 1.0 - (-dt * 14.0).exp();
            self.visibility_alpha += (vis_goal - self.visibility_alpha) * vis_k;
            if (self.visibility_alpha - vis_goal).abs() < 0.004 {
                self.visibility_alpha = vis_goal;
            }
        }

        let show_lyrics_section = cfg.show_lyrics && has_lyrics;
        let target = compute_target_geometry(anchor, cfg, show_lyrics_section, morph_scale_t, dpi);

        if !self.initialized {
            self.cur_shell_x = target.x;
            self.cur_shell_y = target.y;
            self.cur_shell_w = target.w;
            self.cur_shell_h = target.h;
            self.cur_radius = target.radius;
            self.initialized = true;
        } else if dt > 0.0 {
            // Smooth ~260ms exponential spring glide across TopCenter <-> DockAdjacent switches
            // and dock pill resizes.
            let pos_k = 1.0 - (-dt * 16.5).exp();
            let size_k = 1.0 - (-dt * 20.0).exp();

            self.cur_shell_x += (target.x - self.cur_shell_x) * pos_k;
            self.cur_shell_y += (target.y - self.cur_shell_y) * pos_k;
            self.cur_shell_w += (target.w - self.cur_shell_w) * size_k;
            self.cur_shell_h += (target.h - self.cur_shell_h) * size_k;
            self.cur_radius += (target.radius - self.cur_radius) * size_k;

            if (self.cur_shell_x - target.x).abs() < 0.25 {
                self.cur_shell_x = target.x;
            }
            if (self.cur_shell_y - target.y).abs() < 0.25 {
                self.cur_shell_y = target.y;
            }
            if (self.cur_shell_w - target.w).abs() < 0.25 {
                self.cur_shell_w = target.w;
            }
            if (self.cur_shell_h - target.h).abs() < 0.25 {
                self.cur_shell_h = target.h;
            }
            if (self.cur_radius - target.radius).abs() < 0.15 {
                self.cur_radius = target.radius;
            }
        }

        // Keep rendered shell strictly clamped inside the single active monitor horizontally.
        let edge_margin = 8.0 * dpi;
        let mon_l = anchor.mon_left as f32;
        let mon_r = anchor.mon_right as f32;
        let max_x = (mon_r - edge_margin - self.cur_shell_w).max(mon_l + edge_margin);
        self.cur_shell_x = self.cur_shell_x.clamp(mon_l + edge_margin, max_x);

        // Determine if all animations have converged.
        let pos_settled = (self.cur_shell_x - target.x).abs() < 0.3
            && (self.cur_shell_y - target.y).abs() < 0.3
            && (self.cur_shell_w - target.w).abs() < 0.3
            && (self.cur_shell_h - target.h).abs() < 0.3
            && (self.cur_radius - target.radius).abs() < 0.2;
        let expand_settled = (self.expand_progress - expand_goal).abs() < 0.002;
        let vis_settled = (self.visibility_alpha - vis_goal).abs() < 0.004;
        self.settled = pos_settled && expand_settled && vis_settled;

        // Wrap layered window canvas tightly around shell with soft drop-shadow padding.
        let pad_x = (20.0 * dpi).ceil();
        let pad_top = (14.0 * dpi).ceil();
        let pad_bot = (26.0 * dpi).ceil();

        let screen_x = (self.cur_shell_x - pad_x).round();
        let screen_y = (self.cur_shell_y - pad_top).round();
        let local_x = self.cur_shell_x - screen_x;
        let local_y = self.cur_shell_y - screen_y;
        let shell_rect = RectF::new(local_x, local_y, self.cur_shell_w.max(40.0), self.cur_shell_h.max(24.0));

        let canvas_w = (shell_rect.right() + pad_x).ceil().max(64.0) as u32;
        let canvas_h = (shell_rect.bottom() + pad_bot).ceil().max(48.0) as u32;
        let corner_radius = self
            .cur_radius
            .clamp(4.0 * dpi, (shell_rect.h * 0.5).min(shell_rect.w * 0.5));

        build_sub_layout(
            screen_x,
            screen_y,
            canvas_w,
            canvas_h,
            shell_rect,
            corner_radius,
            self.expand_t,
            target.effective_placement,
            target.effective_side,
            self.visibility_alpha,
            show_lyrics_section,
            self.resume_scroll_visible,
            self.badge_width_dip,
            self.hovered_zone,
            dpi,
        )
    }
}

struct TargetGeometry {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    effective_placement: MediaIslandPlacement,
    effective_side: MediaIslandSide,
}

fn compute_target_geometry(
    anchor: &IslandDockAnchor,
    cfg: &MediaIslandConfig,
    show_lyrics_section: bool,
    morph_t: f32,
    dpi: f32,
) -> TargetGeometry {
    let mon_l = anchor.mon_left as f32;
    let mon_t = anchor.mon_top as f32;
    let mon_r = anchor.mon_right as f32;
    let mon_b = anchor.mon_bottom as f32;
    let work_t = (anchor.work_top as f32).max(mon_t);
    let edge_margin = 8.0 * dpi;
    let mon_w = (mon_r - mon_l).max(320.0 * dpi);

    let exp_w = (410.0 * dpi).min((mon_w - edge_margin * 2.0).max(260.0 * dpi));
    let exp_h = if show_lyrics_section {
        if cfg.translate_lyrics {
            394.0 * dpi
        } else {
            324.0 * dpi
        }
    } else {
        196.0 * dpi
    };
    let exp_r = 26.0 * dpi;

    match cfg.placement {
        MediaIslandPlacement::TopCenter => {
            let compact_w = (204.0 * dpi).min(exp_w);
            let compact_h = 38.0 * dpi;
            let compact_r = 19.0 * dpi;

            let w = (compact_w + (exp_w - compact_w) * morph_t).clamp(compact_w * 0.9, mon_w - edge_margin * 2.0);
            let h = (compact_h + (exp_h - compact_h) * morph_t).max(compact_h * 0.9);
            let r = (compact_r + (exp_r - compact_r) * morph_t).clamp(10.0 * dpi, h * 0.5);

            let max_x = (mon_r - edge_margin - w).max(mon_l + edge_margin);
            let x = (mon_l + (mon_w - w) * 0.5).clamp(mon_l + edge_margin, max_x);
            let top_margin = cfg.top_margin.clamp(2.0, 64.0) * dpi;
            let y = (work_t + top_margin).min((mon_b - edge_margin - h).max(mon_t + edge_margin));

            TargetGeometry {
                x,
                y,
                w,
                h,
                radius: r,
                effective_placement: MediaIslandPlacement::TopCenter,
                effective_side: cfg.dock_side,
            }
        }
        MediaIslandPlacement::DockAdjacent => {
            let gap = 10.0 * dpi;
            let min_compact_w = 140.0 * dpi;
            let ideal_compact_w = 212.0 * dpi;

            let has_dock = anchor.dock_pill_w > 16.0 && anchor.dock_pill_h > 16.0;
            let dock_left = if has_dock {
                anchor.dock_pill_screen_x
            } else {
                mon_l + mon_w * 0.35
            };
            let dock_right = if has_dock {
                anchor.dock_pill_screen_x + anchor.dock_pill_w
            } else {
                mon_l + mon_w * 0.65
            };
            let dock_h = if has_dock {
                anchor.dock_pill_h.clamp(36.0 * dpi, 88.0 * dpi)
            } else {
                54.0 * dpi
            };
            let dock_top = if has_dock {
                anchor.dock_pill_screen_y + anchor.dock_hide_offset_y
            } else {
                (anchor.work_bottom as f32).min(mon_b) - dock_h - 10.0 * dpi
            };
            let dock_bottom = dock_top + dock_h;
            let dock_r = if has_dock && anchor.dock_corner_radius > 4.0 {
                anchor.dock_corner_radius.clamp(12.0 * dpi, dock_h * 0.5)
            } else {
                (dock_h * 0.36).clamp(14.0 * dpi, 24.0 * dpi)
            };

            let avail_right = (mon_r - edge_margin) - (dock_right + gap);
            let avail_left = (dock_left - gap) - (mon_l + edge_margin);

            let (effective_side, compact_w, compact_h, compact_r, compact_x, target_bottom) =
                match cfg.dock_side {
                    MediaIslandSide::Right => {
                        if avail_right >= min_compact_w {
                            let cw = avail_right.min(ideal_compact_w);
                            (
                                MediaIslandSide::Right,
                                cw,
                                dock_h,
                                dock_r,
                                dock_right + gap,
                                dock_bottom,
                            )
                        } else if avail_left >= min_compact_w {
                            let cw = avail_left.min(ideal_compact_w);
                            (
                                MediaIslandSide::Left,
                                cw,
                                dock_h,
                                dock_r,
                                dock_left - gap - cw,
                                dock_bottom,
                            )
                        } else {
                            // Dock spans >88% of monitor: perch cleanly above preferred right corner.
                            let cw = (204.0 * dpi).min(mon_w - edge_margin * 2.0);
                            let ch = 38.0 * dpi;
                            let cx = (dock_right - cw).clamp(
                                mon_l + edge_margin,
                                (mon_r - edge_margin - cw).max(mon_l + edge_margin),
                            );
                            (
                                MediaIslandSide::Right,
                                cw,
                                ch,
                                19.0 * dpi,
                                cx,
                                dock_top - 8.0 * dpi,
                            )
                        }
                    }
                    MediaIslandSide::Left => {
                        if avail_left >= min_compact_w {
                            let cw = avail_left.min(ideal_compact_w);
                            (
                                MediaIslandSide::Left,
                                cw,
                                dock_h,
                                dock_r,
                                dock_left - gap - cw,
                                dock_bottom,
                            )
                        } else if avail_right >= min_compact_w {
                            let cw = avail_right.min(ideal_compact_w);
                            (
                                MediaIslandSide::Right,
                                cw,
                                dock_h,
                                dock_r,
                                dock_right + gap,
                                dock_bottom,
                            )
                        } else {
                            // Dock spans >88% of monitor: perch cleanly above preferred left corner.
                            let cw = (204.0 * dpi).min(mon_w - edge_margin * 2.0);
                            let ch = 38.0 * dpi;
                            let cx = dock_left.clamp(
                                mon_l + edge_margin,
                                (mon_r - edge_margin - cw).max(mon_l + edge_margin),
                            );
                            (
                                MediaIslandSide::Left,
                                cw,
                                ch,
                                19.0 * dpi,
                                cx,
                                dock_top - 8.0 * dpi,
                            )
                        }
                    }
                };

            let compact_cx = compact_x + compact_w * 0.5;
            let max_exp_x = (mon_r - edge_margin - exp_w).max(mon_l + edge_margin);
            let exp_x = (compact_cx - exp_w * 0.5).clamp(mon_l + edge_margin, max_exp_x);

            let w = (compact_w + (exp_w - compact_w) * morph_t)
                .clamp(min_compact_w * 0.9, mon_w - edge_margin * 2.0);
            let h = (compact_h + (exp_h - compact_h) * morph_t).max(compact_h * 0.9);
            let r = (compact_r + (exp_r - compact_r) * morph_t).clamp(10.0 * dpi, h * 0.5);

            let max_x = (mon_r - edge_margin - w).max(mon_l + edge_margin);
            let x = (compact_x + (exp_x - compact_x) * morph_t).clamp(mon_l + edge_margin, max_x);
            // Expand upward from bottom alignment so card never clips off bottom of monitor.
            let y = (target_bottom - h).max(mon_t + edge_margin);

            TargetGeometry {
                x,
                y,
                w,
                h,
                radius: r,
                effective_placement: MediaIslandPlacement::DockAdjacent,
                effective_side,
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn build_sub_layout(
    screen_x: f32,
    screen_y: f32,
    canvas_w: u32,
    canvas_h: u32,
    shell_rect: RectF,
    corner_radius: f32,
    expand_t: f32,
    effective_placement: MediaIslandPlacement,
    effective_side: MediaIslandSide,
    visibility_alpha: f32,
    show_lyrics_section: bool,
    resume_scroll_visible: bool,
    badge_width_dip: f32,
    hovered_zone: IslandHitZone,
    dpi: f32,
) -> ComputedIslandLayout {
    let empty = RectF::new(0.0, 0.0, 0.0, 0.0);

    if expand_t < 0.35 {
        let pad_l = 8.0 * dpi;
        let pad_r = 7.0 * dpi;
        let art_d = (shell_rect.h - 12.0 * dpi).clamp(22.0 * dpi, 36.0 * dpi);
        let art_x = shell_rect.x + pad_l;
        let art_y = shell_rect.center_y() - art_d * 0.5;
        let album_rect = RectF::new(art_x, art_y, art_d, art_d);

        let swap_d = 22.0 * dpi;
        let swap_x = (shell_rect.right() - pad_r - swap_d).max(album_rect.right() + 4.0 * dpi);
        let swap_y = shell_rect.center_y() - swap_d * 0.5;
        let toggle_place_rect = RectF::new(swap_x, swap_y, swap_d, swap_d);

        let eq_x = album_rect.right() + 7.0 * dpi;
        let eq_w = (toggle_place_rect.x - 6.0 * dpi - eq_x).max(16.0 * dpi);
        let eq_h = 20.0 * dpi;
        let eq_y = shell_rect.center_y() - eq_h * 0.5;
        let eq_rect = RectF::new(eq_x, eq_y, eq_w, eq_h);

        return ComputedIslandLayout {
            screen_x,
            screen_y,
            canvas_w,
            canvas_h,
            shell_rect,
            corner_radius,
            expand_t,
            effective_placement,
            effective_side,
            visibility_alpha,
            album_rect,
            eq_rect,
            toggle_place_rect,
            like_rect: empty,
            collapse_rect: empty,
            title_rect: empty,
            artist_rect: empty,
            badge_rect: empty,
            lyrics_box_rect: empty,
            lyric_row_rects: [empty, empty, empty],
            resume_scroll_rect: empty,
            resume_scroll_active: false,
            seek_track_rect: empty,
            seek_hit_rect: empty,
            elapsed_rect: empty,
            duration_rect: empty,
            translate_rect: empty,
            shuffle_rect: empty,
            prev_rect: empty,
            play_pause_rect: empty,
            next_rect: empty,
            repeat_rect: empty,
            vol_bar_rect: empty,
            vol_minus_rect: empty,
            vol_track_rect: empty,
            vol_knob_rect: empty,
            vol_plus_rect: empty,
            hovered_zone,
        };
    }

    // Expanded SPOTIISLAND v2.0.0 card layout (5 vertical sections).
    let pad_x = 16.0 * dpi;
    let pad_y = 13.0 * dpi;
    let x0 = shell_rect.x + pad_x;
    let cw = (shell_rect.w - pad_x * 2.0).max(100.0 * dpi);
    let mut cur_y = shell_rect.y + pad_y;

    // Row 0: Header (42 DIP)
    let header_h = 42.0 * dpi;
    let album_rect = RectF::new(x0, cur_y, header_h, header_h);

    let btn_d = 28.0 * dpi;
    let btn_gap = 4.0 * dpi;
    let btn_y = cur_y + (header_h - btn_d) * 0.5;
    let collapse_rect = RectF::new(x0 + cw - btn_d, btn_y, btn_d, btn_d);
    let toggle_place_rect = RectF::new(collapse_rect.x - btn_gap - btn_d, btn_y, btn_d, btn_d);
    let like_rect = RectF::new(toggle_place_rect.x - btn_gap - btn_d, btn_y, btn_d, btn_d);

    let text_x = album_rect.right() + 11.0 * dpi;
    let text_w = (like_rect.x - 8.0 * dpi - text_x).max(40.0 * dpi);
    let title_rect = RectF::new(text_x, cur_y + 2.0 * dpi, text_w, 20.0 * dpi);

    let badge_w = (badge_width_dip.clamp(44.0, 118.0) * dpi).min(text_w * 0.52);
    let badge_h = 15.0 * dpi;
    let artist_w = (text_w - badge_w - 6.0 * dpi).max(24.0 * dpi);
    let artist_rect = RectF::new(text_x, cur_y + 23.0 * dpi, artist_w, 16.0 * dpi);
    let badge_rect = RectF::new(
        artist_rect.right() + 6.0 * dpi,
        cur_y + 23.5 * dpi,
        badge_w,
        badge_h,
    );

    cur_y += header_h;

    // Row 1: Scrollable Karaoke Lyrics Viewport (expands +70 DIP when translate_lyrics is on)
    let (lyrics_box_rect, lyric_row_rects, resume_scroll_rect) = if show_lyrics_section {
        let box_y = cur_y + 9.0 * dpi;
        let box_h = (shell_rect.bottom() - pad_y - box_y - 108.0 * dpi)
            .clamp(64.0 * dpi, 220.0 * dpi);
        let lbox = RectF::new(x0, box_y, cw, box_h);
        let row_pad_x = 8.0 * dpi;
        let row_pad_y = 5.0 * dpi;
        let inner_h = (box_h - row_pad_y * 2.0).max(30.0 * dpi);
        let h_prev = inner_h * 0.28;
        let h_curr = inner_h * 0.44;
        let h_next = inner_h * 0.28;
        let row_w = (cw - row_pad_x * 2.0).max(20.0);
        let r0 = RectF::new(x0 + row_pad_x, box_y + row_pad_y, row_w, h_prev);
        let r1 = RectF::new(x0 + row_pad_x, r0.bottom(), row_w, h_curr);
        let r2 = RectF::new(x0 + row_pad_x, r1.bottom(), row_w, h_next);
        let pill_w = (132.0 * dpi).min((cw - 24.0 * dpi).max(80.0));
        let pill_h = 24.0 * dpi;
        let pill_x = lbox.x + (lbox.w - pill_w) * 0.5;
        let pill_y = lbox.bottom() - pill_h - 7.0 * dpi;
        let resume_rect = RectF::new(pill_x, pill_y, pill_w, pill_h);
        cur_y = lbox.bottom() + 7.0 * dpi;
        (lbox, [r0, r1, r2], resume_rect)
    } else {
        cur_y += 9.0 * dpi;
        (RectF::new(x0, cur_y, cw, 0.0), [empty, empty, empty], empty)
    };

    // Row 2: Seek Slider & M:SS timestamps
    let seek_h = 4.5 * dpi;
    let seek_track_rect = RectF::new(x0 + 2.0 * dpi, cur_y + 6.0 * dpi, cw - 4.0 * dpi, seek_h);
    let seek_hit_rect = RectF::new(x0, cur_y, cw, 18.0 * dpi);
    let ts_y = seek_track_rect.bottom() + 4.0 * dpi;
    let ts_w = 46.0 * dpi;
    let ts_h = 13.0 * dpi;
    let elapsed_rect = RectF::new(x0 + 1.0 * dpi, ts_y, ts_w, ts_h);
    let duration_rect = RectF::new(x0 + cw - ts_w - 1.0 * dpi, ts_y, ts_w, ts_h);

    cur_y = elapsed_rect.bottom() + 4.0 * dpi;

    // Row 3: A/文 Translate Toggle (left) + Centered Spotify Playback Cluster
    let ctrl_h = 36.0 * dpi;
    let small_btn = 30.0 * dpi;
    let play_btn = 36.0 * dpi;
    let gap = 12.0 * dpi;
    let total_ctrl_w = small_btn * 4.0 + play_btn + gap * 4.0;
    let ctrl_x0 = x0 + (cw - total_ctrl_w) * 0.5;
    let small_y = cur_y + (ctrl_h - small_btn) * 0.5;

    let translate_rect = RectF::new(x0, small_y, small_btn, small_btn);
    let shuffle_rect = RectF::new(ctrl_x0, small_y, small_btn, small_btn);
    let prev_rect = RectF::new(shuffle_rect.right() + gap, small_y, small_btn, small_btn);
    let play_pause_rect = RectF::new(prev_rect.right() + gap, cur_y, play_btn, play_btn);
    let next_rect = RectF::new(play_pause_rect.right() + gap, small_y, small_btn, small_btn);
    let repeat_rect = RectF::new(next_rect.right() + gap, small_y, small_btn, small_btn);

    cur_y += ctrl_h + 7.0 * dpi;

    // Row 4: Always-Visible Inline DirectionalVolumeBar (- · Speaker Mute · Slider · +)
    let vol_h = 32.0 * dpi;
    let vol_y = cur_y.min(shell_rect.bottom() - pad_y - vol_h);
    let vol_bar_rect = RectF::new(x0, vol_y, cw, vol_h);
    let end_btn_w = 32.0 * dpi;
    let vol_minus_rect = RectF::new(x0, vol_y, end_btn_w, vol_h);
    let vol_plus_rect = RectF::new(x0 + cw - end_btn_w, vol_y, end_btn_w, vol_h);

    let mute_d = 26.0 * dpi;
    let vol_knob_rect = RectF::new(
        vol_minus_rect.right() + 2.0 * dpi,
        vol_y + (vol_h - mute_d) * 0.5,
        mute_d,
        mute_d,
    );

    let track_x = vol_knob_rect.right() + 6.0 * dpi;
    let track_w = (vol_plus_rect.x - 6.0 * dpi - track_x).max(24.0 * dpi);
    let vol_track_rect = RectF::new(track_x, vol_y + 2.0 * dpi, track_w, vol_h - 4.0 * dpi);

    ComputedIslandLayout {
        screen_x,
        screen_y,
        canvas_w,
        canvas_h,
        shell_rect,
        corner_radius,
        expand_t,
        effective_placement,
        effective_side,
        visibility_alpha,
        album_rect,
        eq_rect: empty,
        toggle_place_rect,
        like_rect,
        collapse_rect,
        title_rect,
        artist_rect,
        badge_rect,
        lyrics_box_rect,
        lyric_row_rects,
        resume_scroll_rect,
        resume_scroll_active: show_lyrics_section && resume_scroll_visible,
        seek_track_rect,
        seek_hit_rect,
        elapsed_rect,
        duration_rect,
        translate_rect,
        shuffle_rect,
        prev_rect,
        play_pause_rect,
        next_rect,
        repeat_rect,
        vol_bar_rect,
        vol_minus_rect,
        vol_track_rect,
        vol_knob_rect,
        vol_plus_rect,
        hovered_zone,
    }
}

#[inline]
fn ease_in_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t < 0.5 {
        4.0 * t * t * t
    } else {
        1.0 - (-2.0 * t + 2.0).powi(3) * 0.5
    }
}

#[inline]
fn ease_out_back(t: f32, amplitude: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = amplitude.max(0.0) * 1.70158;
    let c3 = c1 + 1.0;
    1.0 + c3 * (t - 1.0).powi(3) + c1 * (t - 1.0).powi(2)
}

#[inline]
fn point_in_rounded_rect(px: f32, py: f32, rect: RectF, radius: f32) -> bool {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return false;
    }
    let hw = rect.w * 0.5;
    let hh = rect.h * 0.5;
    let r = radius.min(hw).min(hh).max(0.0);
    let qx = (px - (rect.x + hw)).abs() - hw + r;
    let qy = (py - (rect.y + hh)).abs() - hh + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r <= 1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_anchor() -> IslandDockAnchor {
        IslandDockAnchor {
            mon_left: 0,
            mon_top: 0,
            mon_right: 1920,
            mon_bottom: 1080,
            work_top: 0,
            work_bottom: 1080,
            dpi_scale: 1.0,
            dock_pill_screen_x: 660.0,
            dock_pill_screen_y: 1010.0,
            dock_pill_w: 600.0,
            dock_pill_h: 58.0,
            dock_hide_offset_y: 0.0,
            dock_corner_radius: 20.0,
        }
    }

    #[test]
    fn top_center_centers_horizontally_and_expands_downward() {
        let anchor = sample_anchor();
        let cfg = MediaIslandConfig {
            placement: MediaIslandPlacement::TopCenter,
            ..Default::default()
        };
        let mut anim = IslandAnimator::new();
        let collapsed = anim.step(0.016, &anchor, &cfg, true, true);
        let cx = collapsed.screen_x + collapsed.shell_rect.center_x();
        assert!((cx - 960.0).abs() < 2.0, "expected centered, got {}", cx);
        let top_collapsed = collapsed.screen_y + collapsed.shell_rect.y;

        anim.set_expanded(true);
        let mut expanded = collapsed;
        for _ in 0..45 {
            expanded = anim.step(0.016, &anchor, &cfg, true, true);
        }
        assert!(!anim.is_animating());
        let top_expanded = expanded.screen_y + expanded.shell_rect.y;
        assert!((top_expanded - top_collapsed).abs() < 1.5);
        assert!(expanded.shell_rect.h > 280.0);
        assert!(expanded.lyrics_box_rect.h > 60.0);
    }

    #[test]
    fn dock_adjacent_flips_when_right_is_blocked_and_stays_inside_single_monitor() {
        // Multi-monitor negative coordinates + wide dock pushed near right edge
        let mut anchor = sample_anchor();
        anchor.mon_left = -1920;
        anchor.mon_right = 0;
        anchor.dock_pill_screen_x = -650.0;
        anchor.dock_pill_w = 620.0; // only 30px left on right side -> must auto-flip Left!

        let cfg = MediaIslandConfig {
            placement: MediaIslandPlacement::DockAdjacent,
            dock_side: MediaIslandSide::Right,
            ..Default::default()
        };
        let mut anim = IslandAnimator::new();
        let layout = anim.step(0.016, &anchor, &cfg, false, false);
        assert_eq!(layout.effective_side, MediaIslandSide::Left);
        let shell_left = layout.screen_x + layout.shell_rect.x;
        let shell_right = shell_left + layout.shell_rect.w;
        assert!(shell_left >= anchor.mon_left as f32 + 7.5);
        assert!(shell_right <= anchor.mon_right as f32 - 7.5);
        assert!(shell_right <= anchor.dock_pill_screen_x);
    }

    #[test]
    fn dock_adjacent_perches_above_when_dock_spans_full_width() {
        let mut anchor = sample_anchor();
        anchor.dock_pill_screen_x = 40.0;
        anchor.dock_pill_w = 1840.0;

        let cfg = MediaIslandConfig {
            placement: MediaIslandPlacement::DockAdjacent,
            dock_side: MediaIslandSide::Right,
            ..Default::default()
        };
        let mut anim = IslandAnimator::new();
        let layout = anim.step(0.016, &anchor, &cfg, false, false);
        let shell_bottom = layout.screen_y + layout.shell_rect.bottom();
        assert!(shell_bottom < anchor.dock_pill_screen_y);
        let shell_right = layout.screen_x + layout.shell_rect.right();
        assert!(shell_right <= anchor.mon_right as f32 - 7.5);
    }

    #[test]
    fn smooth_glide_converges_between_top_and_dock() {
        let anchor = sample_anchor();
        let mut cfg = MediaIslandConfig {
            placement: MediaIslandPlacement::DockAdjacent,
            ..Default::default()
        };
        let mut anim = IslandAnimator::new();
        let start = anim.step(0.016, &anchor, &cfg, false, true);
        let start_y = start.screen_y + start.shell_rect.y;
        assert!(start_y > 900.0);

        cfg.placement = MediaIslandPlacement::TopCenter;
        let mid = anim.step(0.016, &anchor, &cfg, false, true);
        assert!(anim.is_animating());
        let mid_y = mid.screen_y + mid.shell_rect.y;
        assert!(mid_y < start_y && mid_y > 20.0);

        let mut end = mid;
        for _ in 0..80 {
            end = anim.step(0.016, &anchor, &cfg, false, true);
        }
        assert!(!anim.is_animating());
        let end_y = end.screen_y + end.shell_rect.y;
        assert!((end_y - 10.0).abs() < 1.5);
    }

    #[test]
    fn hit_test_and_snap_from_drag() {
        let anchor = sample_anchor();
        let cfg = MediaIslandConfig::default();
        let mut anim = IslandAnimator::new();
        assert_eq!(
            anim.snap_from_drag(960.0, 120.0, &anchor),
            (MediaIslandPlacement::TopCenter, MediaIslandSide::Right)
        );
        assert_eq!(
            anim.snap_from_drag(300.0, 980.0, &anchor),
            (MediaIslandPlacement::DockAdjacent, MediaIslandSide::Left)
        );

        anim.set_expanded(true);
        let mut layout = anim.step(0.016, &anchor, &cfg, true, true);
        for _ in 0..45 {
            layout = anim.step(0.016, &anchor, &cfg, true, true);
        }
        assert_eq!(
            layout.hit_test(layout.play_pause_rect.center_x(), layout.play_pause_rect.center_y()),
            IslandHitZone::PlayPause
        );
        assert_eq!(
            layout.hit_test(layout.toggle_place_rect.center_x(), layout.toggle_place_rect.center_y()),
            IslandHitZone::TogglePlacement
        );
        assert_eq!(
            layout.hit_test(layout.vol_knob_rect.center_x(), layout.vol_knob_rect.center_y()),
            IslandHitZone::VolumeMute
        );
        assert_eq!(
            layout.hit_test(layout.lyric_row_rects[1].center_x(), layout.lyric_row_rects[1].center_y()),
            IslandHitZone::LyricLine(1)
        );
        assert_eq!(layout.hit_test(0.0, 0.0), IslandHitZone::None);
    }

    #[test]
    fn set_shell_origin_glides_from_drop_and_high_dpi_volume_pad_matches() {
        let mut anchor = sample_anchor();
        anchor.dpi_scale = 2.0;
        let cfg = MediaIslandConfig {
            placement: MediaIslandPlacement::TopCenter,
            ..Default::default()
        };
        let mut anim = IslandAnimator::new();
        let _ = anim.step(0.016, &anchor, &cfg, false, false);

        // Simulate releasing a drag at (400, 420) and gliding back to TopCenter
        anim.set_shell_origin(400.0, 420.0);
        assert!(anim.is_animating());
        let first = anim.step(0.016, &anchor, &cfg, false, false);
        let first_y = first.screen_y + first.shell_rect.y;
        assert!(first_y < 420.0 && first_y > 200.0, "expected smooth glide from drop, got {}", first_y);

        // Verify high-DPI volume_ratio_at aligns with proportional 0.21 * h groove endpoints
        anim.set_expanded(true);
        let mut expanded = first;
        for _ in 0..60 {
            expanded = anim.step(0.016, &anchor, &cfg, false, false);
        }
        let pad = expanded.vol_track_rect.h * 0.21;
        let start_x = expanded.vol_track_rect.x + pad;
        let end_x = expanded.vol_track_rect.right() - pad;
        assert!((expanded.volume_ratio_at(start_x) - 0.0).abs() < 0.001);
        assert!((expanded.volume_ratio_at(end_x) - 1.0).abs() < 0.001);
        assert!((expanded.volume_ratio_at((start_x + end_x) * 0.5) - 0.5).abs() < 0.001);
    }

    #[test]
    fn v2_translate_expansion_and_new_hit_zones() {
        let anchor = sample_anchor();
        let mut cfg = MediaIslandConfig {
            placement: MediaIslandPlacement::DockAdjacent,
            dock_side: MediaIslandSide::Right,
            show_lyrics: true,
            translate_lyrics: false,
            ..Default::default()
        };
        let mut anim = IslandAnimator::new();
        anim.set_expanded(true);
        let mut plain = anim.step(0.016, &anchor, &cfg, true, true);
        for _ in 0..50 {
            plain = anim.step(0.016, &anchor, &cfg, true, true);
        }
        let bottom_plain = plain.screen_y + plain.shell_rect.bottom();

        cfg.translate_lyrics = true;
        anim.set_resume_scroll_visible(true);
        anim.set_badge_width_dip(92.0);
        let mut trans = anim.step(0.016, &anchor, &cfg, true, true);
        for _ in 0..50 {
            trans = anim.step(0.016, &anchor, &cfg, true, true);
        }
        let bottom_trans = trans.screen_y + trans.shell_rect.bottom();

        // DockAdjacent expands strictly upward so bottom stays pinned with the dock.
        assert!((bottom_trans - bottom_plain).abs() < 1.5);
        assert!(
            trans.shell_rect.h >= plain.shell_rect.h + 68.0,
            "expected +70 DIP expansion, plain={} trans={}",
            plain.shell_rect.h,
            trans.shell_rect.h
        );
        assert!(trans.lyrics_box_rect.h >= plain.lyrics_box_rect.h + 68.0);
        assert!(trans.badge_rect.w >= 88.0);

        // Hit zones & wheel hover scopes
        assert_eq!(
            trans.hit_test(trans.translate_rect.center_x(), trans.translate_rect.center_y()),
            IslandHitZone::TranslateToggle
        );
        assert_eq!(
            trans.hit_test(trans.resume_scroll_rect.center_x(), trans.resume_scroll_rect.center_y()),
            IslandHitZone::ResumeAutoScroll
        );
        assert!(trans.is_over_lyrics(trans.lyrics_box_rect.center_x(), trans.lyrics_box_rect.center_y()));
        assert!(!trans.is_over_lyrics(trans.vol_bar_rect.center_x(), trans.vol_bar_rect.center_y()));
        assert!(trans.is_over_volume(trans.vol_bar_rect.center_x(), trans.vol_bar_rect.center_y()));
        assert!(!trans.is_over_volume(trans.lyrics_box_rect.center_x(), trans.lyrics_box_rect.center_y()));
        // Translate button sits cleanly left of Shuffle without overlapping it.
        assert!(trans.translate_rect.right() <= trans.shuffle_rect.x + 1.0);
    }
}
