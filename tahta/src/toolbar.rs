//! Floating tool/brush/action bar — the *only* control surface this app
//! needs, by design: interactive flat panels have no keyboard, so every
//! mode change (tool, brush, color, undo, clear, dual-zone) must be
//! reachable by tapping a button here. Buttons are sized well above the
//! 48-64px floor for finger/chalk-stylus hit targets.

use bacak_dil::trt;
use glam::Vec2;

use crate::board::{BoardBackground, GridPattern};
use crate::brush::BrushType;
use crate::font_atlas::{FontAtlas, GlyphVertex};
use crate::stroke::{push_circle, push_line, push_rect, Vertex};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Pen,
    Hand,
    Eraser,
    /// Drag from center outward; releases a perfect circle stroke sized to
    /// the drag radius — see `input_handler`'s `compass_preview`.
    Compass,
}

/// Which erase behavior the Eraser tool currently uses — toggled by
/// tapping the Eraser toolbar button again while it's already selected
/// (the only discoverable way to reach it without a keyboard).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EraserMode {
    /// Rubs out only the ink within the eraser's radius (default) —
    /// splits a stroke rather than deleting it whole.
    Area,
    /// Deletes an entire stroke/object if any part of it is touched.
    Object,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ToolbarAction {
    SelectTool(Tool),
    /// Ballpoint → Calligraphy → Highlighter → LaserPointer → ...
    CycleBrush,
    /// Steps through the fixed 5-color palette.
    CycleColor,
    Undo,
    /// Re-applies the last undone step (the page's redo stack).
    Redo,
    Clear,
    ToggleZone,
    /// Shows/hides the draggable, rotatable straightedge overlay.
    ToggleRuler,
    /// Shows/hides the draggable, rotatable set-square overlay.
    ToggleSetSquare,
    /// Shows/hides the draggable, rotatable protractor overlay.
    ToggleProtractor,
    /// Shows/hides the draggable calculator panel.
    ToggleCalculator,
    /// Shows/hides the draggable stopwatch panel.
    ToggleStopwatch,
    /// Shows/hides the draggable dice panel.
    ToggleDice,
    /// Shows/hides the draggable, resizable spotlight overlay.
    ToggleSpotlight,
    /// Shows/hides the draggable, resizable magnifier lens.
    ToggleMagnifier,
    /// Shows/hides the draggable text box panel (on-screen keyboard + live text).
    ToggleTextBox,
    /// Shows/hides the draggable function-graph panel (`graph.rs`).
    ToggleGraph,
    /// Shows/hides the draggable 3D solid + section panel (`solid.rs`).
    ToggleSolid,
    /// Shows/hides the draggable periodic table panel (`periodic.rs`).
    TogglePeriodic,
    /// Shows/hides the draggable atom model panel (`atom.rs`).
    ToggleAtom,
    /// Shows/hides the draggable 3D molecule panel (`molecule.rs`).
    ToggleMolecule,
    /// Shows/hides the equation balancing / mole panel (`reaction.rs`).
    ToggleReaction,
    /// Shows/hides the lab equipment panel (`lab.rs`).
    ToggleLab,
    /// Shows/hides the gas laws panel (`gas.rs`).
    ToggleGas,
    /// Shows/hides the projectile motion panel (`motion.rs`).
    ToggleMotion,
    /// Shows/hides the force / vector panel (`force.rs`).
    ToggleForce,
    /// Shows/hides the DC circuit panel (`circuit.rs`).
    ToggleCircuit,
    /// Shows/hides the optics panel (`optics.rs`).
    ToggleOptics,
    /// Shows/hides the waves and oscillations panel (`waves.rs`).
    ToggleWaves,
    /// Shows/hides the Earth's motions / seasons panel (`earth.rs`).
    ToggleEarth,
    /// Shows/hides the map / topography panel (`topo.rs`).
    ToggleTopo,
    /// Shows/hides the Moon's motions panel (`moon.rs`).
    ToggleMoon,
    /// Shows/hides the coordinates / local time panel (`coords.rs`).
    ToggleCoords,
    /// Shows/hides the climate graph panel (`climate.rs`).
    ToggleClimate,
    /// Shows/hides the population pyramid panel (`population.rs`).
    TogglePopulation,
    /// Shows/hides the blank map panel (`blankmap.rs`).
    ToggleBlankMap,
    /// "Sor": frame part of the board, ask the school's YZsunucu.
    ToggleAsk,
    /// Opens EBA in the system browser (see `masaustu.rs`).
    OpenBrowser,
    /// Adds what's on screen behind the board (the browser, a video, any
    /// app) as a new page to write on.
    CaptureScreen,
    /// Frame part of the PDF page: it goes to a new page as a picture
    /// that can be moved and resized.
    CropToPage,
    /// Steps through the curated background+grid presets.
    CycleBackground,
    PrevPage,
    NextPage,
    /// Tapped page dot: jump straight to that page.
    GoToPage(usize),
    /// Deletes the current page — takes a second tap to confirm; the
    /// board before the deletion is kept as the backup file.
    DeletePage,
    /// Writes every page's ink to a multi-page PDF file — a one-shot
    /// action like Undo/Clear, not a toggle.
    ExportPdf,
    /// Minimizes the (fullscreen) window back to the desktop — a one-shot
    /// action, not a toggle. See `App::minimize_to_desktop`.
    MinimizeToDesktop,
    /// Starts an empty board (all pages) — takes a second tap to confirm;
    /// the old board is kept as a backup file.
    NewBoard,
    /// Shows/hides the "Aç" panel: a PDF from the usual folders or a USB
    /// stick, or the backup board (see `opener.rs`).
    OpenFile,
    /// Shows/hides the "Hakkında" card (see `about.rs`).
    ToggleAbout,
}

/// What the toolbar needs to know to draw each button's current-state
/// glyph (which tool/brush/color/page is active, whether dual-zone is on).
pub struct ToolbarState {
    pub active_tool: Tool,
    pub brush_type: BrushType,
    pub color: [f32; 4],
    pub zone_enabled: bool,
    pub eraser_mode: EraserMode,
    pub background: BoardBackground,
    pub grid: GridPattern,
    pub page_index: usize,
    pub page_count: usize,
    pub ruler_visible: bool,
    pub setsquare_visible: bool,
    pub protractor_visible: bool,
    pub calculator_visible: bool,
    pub stopwatch_visible: bool,
    pub dice_visible: bool,
    pub spotlight_visible: bool,
    pub magnifier_visible: bool,
    pub textbox_visible: bool,
    pub graph_visible: bool,
    pub ask_visible: bool,
    pub solid_visible: bool,
    pub periodic_visible: bool,
    pub atom_visible: bool,
    pub molecule_visible: bool,
    pub reaction_visible: bool,
    pub lab_visible: bool,
    pub gas_visible: bool,
    pub motion_visible: bool,
    pub force_visible: bool,
    pub circuit_visible: bool,
    pub optics_visible: bool,
    pub waves_visible: bool,
    pub earth_visible: bool,
    pub topo_visible: bool,
    pub moon_visible: bool,
    pub coords_visible: bool,
    pub climate_visible: bool,
    pub population_visible: bool,
    pub blankmap_visible: bool,
    /// "Alanı yeni sayfaya al" waits for its frame.
    pub crop_armed: bool,
    /// The page has a PDF image to cut from (glyph dims otherwise).
    pub crop_available: bool,
    /// Undo/Redo glyphs dim when the page has nothing to take back/redo.
    pub can_undo: bool,
    pub can_redo: bool,
    /// The first "New board" tap is waiting for its confirming second tap.
    pub new_board_armed: bool,
    /// Same for "Bu sayfayı sil".
    pub delete_page_armed: bool,
    pub opener_visible: bool,
    pub about_visible: bool,
}

// Scaled down toward the dock's ~36px icon / ~10px gap proportions
// (`bacak-compositor/src/state.rs::dock_tiles_for`, dock_height=56 ->
// tile≈35.84px, gap≈10.08px) while staying close to a touch/chalk-stylus
// target size — going all the way to the dock's mouse-first 36px would be
// too small to reliably tap on a large panel.
const BUTTON_SIZE: f32 = 44.0;
const BUTTON_GAP: f32 = 8.0;
const BAR_MARGIN: f32 = 10.0;
/// The window is fullscreen and bacak-compositor hides its dock while a
/// fullscreen window is up (`plugins/dock.rs::output_has_fullscreen`), so
/// the bar sits at the bottom edge — only a small gap, nothing to clear.
const BAR_BOTTOM_MARGIN: f32 = 12.0;
/// Gap between the bar and a group's flyout, and between the flyout and
/// the buttons it contains.
const FLYOUT_GAP: f32 = 8.0;
/// Page dots: spacing (each dot's tap cell width), tap band height above
/// the bar, and how many are drawn at most.
const PAGE_DOT_GAP: f32 = 30.0;
const PAGE_DOT_ZONE: f32 = 34.0;
const MAX_PAGE_DOTS: usize = 20;

const COLOR_BAR_BG: [f32; 4] = [0.12, 0.13, 0.17, 0.92];
const COLOR_BUTTON_IDLE: [f32; 4] = [0.22, 0.24, 0.30, 1.0];
const COLOR_BUTTON_ACTIVE: [f32; 4] = [0.23, 0.51, 0.96, 1.0]; // accent blue
const COLOR_GLYPH: [f32; 4] = [0.95, 0.95, 0.97, 1.0];
const COLOR_GLYPH_DISABLED: [f32; 4] = [0.95, 0.95, 0.97, 0.3];
const COLOR_SEPARATOR: [f32; 4] = [1.0, 1.0, 1.0, 0.10];
const COLOR_EXPAND_BADGE: [f32; 4] = [0.95, 0.95, 0.97, 0.9];
const COLOR_TOOLTIP_BG: [f32; 4] = [0.06, 0.07, 0.09, 1.0];
const COLOR_TOOLTIP_BORDER: [f32; 4] = [1.0, 1.0, 1.0, 0.28];
/// Gap between a hovered button and its name label above it.
const TOOLTIP_GAP: f32 = 8.0;

/// One toolbar slot: either applies its action directly, or (a `Group`)
/// opens a small flyout of related actions above the bar when tapped —
/// this is what keeps the bar itself down to a single row of ~14 slots
/// instead of 23 flat buttons across two rows.
enum Entry {
    Direct(ToolbarAction),
    /// Trigger button reuses the first action's glyph plus a small
    /// "expand" badge, and reads as active if any child action is active
    /// (so e.g. the drafting-tools group highlights when the ruler is
    /// out, even collapsed).
    Group(&'static [ToolbarAction]),
}

const ENTRIES: &[Entry] = &[
    Entry::Direct(ToolbarAction::SelectTool(Tool::Pen)),
    Entry::Direct(ToolbarAction::SelectTool(Tool::Hand)),
    Entry::Direct(ToolbarAction::SelectTool(Tool::Eraser)),
    Entry::Direct(ToolbarAction::SelectTool(Tool::Compass)),
    Entry::Direct(ToolbarAction::CycleBrush),
    Entry::Direct(ToolbarAction::CycleColor),
    Entry::Direct(ToolbarAction::Undo),
    Entry::Direct(ToolbarAction::Redo),
    Entry::Direct(ToolbarAction::Clear),
    Entry::Group(&[ToolbarAction::ToggleRuler, ToolbarAction::ToggleSetSquare, ToolbarAction::ToggleProtractor]),
    Entry::Group(&[ToolbarAction::ToggleCalculator, ToolbarAction::ToggleStopwatch, ToolbarAction::ToggleDice]),
    Entry::Group(&[ToolbarAction::ToggleSpotlight, ToolbarAction::ToggleMagnifier]),
    Entry::Direct(ToolbarAction::ToggleGraph),
    Entry::Direct(ToolbarAction::ToggleSolid),
    // Chemistry.
    Entry::Group(&[ToolbarAction::TogglePeriodic, ToolbarAction::ToggleAtom, ToolbarAction::ToggleMolecule, ToolbarAction::ToggleReaction, ToolbarAction::ToggleGas, ToolbarAction::ToggleLab]),
    // Physics.
    Entry::Group(&[ToolbarAction::ToggleMotion, ToolbarAction::ToggleForce, ToolbarAction::ToggleCircuit, ToolbarAction::ToggleOptics, ToolbarAction::ToggleWaves]),
    // Geography.
    Entry::Group(&[ToolbarAction::ToggleEarth, ToolbarAction::ToggleMoon, ToolbarAction::ToggleCoords, ToolbarAction::ToggleClimate, ToolbarAction::TogglePopulation, ToolbarAction::ToggleBlankMap, ToolbarAction::ToggleTopo]),
    Entry::Direct(ToolbarAction::ToggleAsk),
    Entry::Direct(ToolbarAction::ToggleTextBox),
    Entry::Direct(ToolbarAction::OpenBrowser),
    Entry::Direct(ToolbarAction::CaptureScreen),
    Entry::Direct(ToolbarAction::CropToPage),
    Entry::Group(&[
        ToolbarAction::ToggleZone,
        ToolbarAction::CycleBackground,
        ToolbarAction::ExportPdf,
        ToolbarAction::PrevPage,
        ToolbarAction::NextPage,
        ToolbarAction::DeletePage,
        ToolbarAction::NewBoard,
        ToolbarAction::OpenFile,
        ToolbarAction::ToggleAbout,
    ]),
    Entry::Direct(ToolbarAction::MinimizeToDesktop),
];

/// Local index right before which a thin separator is drawn: tool-select
/// (0-3) | brush/color/undo/redo/clear (4-8) | drafting/widget/view groups
/// (9-11) + function graph, solids, chemistry, physics, geography, "Sor"
/// (12-17) | text/browser/screen grab/PDF area to a page (18-21) | page
/// group (22) | minimize (23).
const SEPARATOR_BEFORE: [usize; 5] = [4, 9, 18, 22, 23];

/// Bottom-center floating toolbar. Screen-space, never affected by canvas
/// pan/zoom, recomputed each frame from the current window size (though
/// `open_group` — see below — only ever changes from a tap, not a resize).
pub struct Toolbar {
    bar_rect: (Vec2, Vec2), // (top_left, size)
    button_rects: Vec<(Vec2, Vec2)>,
    /// Index into `ENTRIES` of the currently-open group flyout, if any.
    /// The one piece of state `Toolbar` carries across frames — everything
    /// else here is recomputed from scratch by `layout()`.
    open_group: Option<usize>,
    /// Page count, for hit-testing the page dots (set by `set_page_count`
    /// before each touch is routed).
    page_count: usize,
    screen_width: f32,
}

impl Toolbar {
    pub fn layout(screen_size: Vec2) -> Self {
        let bar_w = row_content_width(ENTRIES.len()) + BAR_MARGIN * 2.0;
        let bar_h = BUTTON_SIZE + BAR_MARGIN * 2.0;
        let bar_top_left = Vec2::new(
            (screen_size.x - bar_w) / 2.0,
            screen_size.y - bar_h - BAR_BOTTOM_MARGIN,
        );
        let row_y = bar_top_left.y + BAR_MARGIN;

        let button_rects = (0..ENTRIES.len())
            .map(|i| {
                let x = bar_top_left.x + BAR_MARGIN + i as f32 * (BUTTON_SIZE + BUTTON_GAP);
                (Vec2::new(x, row_y), Vec2::splat(BUTTON_SIZE))
            })
            .collect();

        Self { bar_rect: (bar_top_left, Vec2::new(bar_w, bar_h)), button_rects, open_group: None, page_count: 1, screen_width: screen_size.x }
    }

    pub fn set_page_count(&mut self, count: usize) {
        self.page_count = count;
    }

    /// Centers of the page dots above the bar (none for a single page).
    fn page_dot_centers(&self, count: usize) -> Vec<Vec2> {
        if count <= 1 {
            return Vec::new();
        }
        let n = count.min(MAX_PAGE_DOTS);
        let total_w = (n - 1) as f32 * PAGE_DOT_GAP;
        let start_x = self.bar_rect.0.x + self.bar_rect.1.x / 2.0 - total_w / 2.0;
        let y = self.bar_rect.0.y - PAGE_DOT_ZONE / 2.0;
        (0..n).map(|i| Vec2::new(start_x + i as f32 * PAGE_DOT_GAP, y)).collect()
    }

    /// Index of the page dot under `point` — each dot owns a finger-sized
    /// cell, far larger than the dot itself.
    fn page_dot_at(&self, point: Vec2) -> Option<usize> {
        self.page_dot_centers(self.page_count)
            .iter()
            .position(|c| (point.x - c.x).abs() <= PAGE_DOT_GAP / 2.0 && (point.y - c.y).abs() <= PAGE_DOT_ZONE / 2.0)
    }

    /// True if `point` lands anywhere on the toolbar's background, or on
    /// the open group's flyout — used to swallow touches so they never
    /// start a stroke, even between buttons.
    pub fn contains(&self, point: Vec2) -> bool {
        if rect_contains(self.bar_rect, point) || self.page_dot_at(point).is_some() {
            return true;
        }
        self.open_group.is_some_and(|gi| rect_contains(self.flyout_rect(gi), point))
    }

    /// True while a group's flyout is open — `input_handler` uses this to
    /// close it on any touch that lands outside `contains()` entirely
    /// (tapping the canvas elsewhere dismisses an open flyout).
    pub fn has_open_group(&self) -> bool {
        self.open_group.is_some()
    }

    pub fn close_group(&mut self) {
        self.open_group = None;
    }

    /// Which action (if any) `point` picks. Tapping a `Group` trigger
    /// toggles its flyout open/closed instead of returning an action;
    /// tapping a child inside an open flyout returns that action and
    /// closes the flyout; tapping bar padding or a different trigger
    /// closes whatever was open.
    pub fn hit_test(&mut self, point: Vec2) -> Option<ToolbarAction> {
        if let Some(gi) = self.open_group {
            if let Entry::Group(actions) = &ENTRIES[gi] {
                for (rect, action) in self.flyout_child_rects(gi).into_iter().zip(*actions) {
                    if rect_contains(rect, point) {
                        // "New board" asks for a confirming second tap on
                        // the same button, so its flyout stays open (the
                        // handler closes it once confirmed).
                        if !matches!(action, ToolbarAction::NewBoard | ToolbarAction::DeletePage) {
                            self.open_group = None;
                        }
                        return Some(*action);
                    }
                }
            }
        }

        if let Some(page) = self.page_dot_at(point) {
            self.open_group = None;
            return Some(ToolbarAction::GoToPage(page));
        }

        for (i, rect) in self.button_rects.iter().enumerate() {
            if rect_contains(*rect, point) {
                return match &ENTRIES[i] {
                    Entry::Direct(action) => {
                        self.open_group = None;
                        Some(*action)
                    }
                    Entry::Group(_) => {
                        self.open_group = if self.open_group == Some(i) { None } else { Some(i) };
                        None
                    }
                };
            }
        }

        self.open_group = None;
        None
    }

    /// Flyout panel rect for group `gi`, centered above its trigger button.
    fn flyout_rect(&self, gi: usize) -> (Vec2, Vec2) {
        let Entry::Group(actions) = &ENTRIES[gi] else { return (Vec2::ZERO, Vec2::ZERO) };
        let (trigger_pos, trigger_size) = self.button_rects[gi];
        let w = row_content_width(actions.len()) + BAR_MARGIN * 2.0;
        let h = BUTTON_SIZE + BAR_MARGIN * 2.0;
        let cx = trigger_pos.x + trigger_size.x / 2.0;
        // Centered on its button, but never past the screen's edges.
        let x = (cx - w / 2.0).min(self.screen_width - w - FLYOUT_GAP).max(FLYOUT_GAP);
        let top_left = Vec2::new(x, self.bar_rect.0.y - FLYOUT_GAP - h);
        (top_left, Vec2::new(w, h))
    }

    fn flyout_child_rects(&self, gi: usize) -> Vec<(Vec2, Vec2)> {
        let Entry::Group(actions) = &ENTRIES[gi] else { return Vec::new() };
        let (flyout_pos, _) = self.flyout_rect(gi);
        let y = flyout_pos.y + BAR_MARGIN;
        (0..actions.len())
            .map(|i| {
                let x = flyout_pos.x + BAR_MARGIN + i as f32 * (BUTTON_SIZE + BUTTON_GAP);
                (Vec2::new(x, y), Vec2::splat(BUTTON_SIZE))
            })
            .collect()
    }

    pub fn render(&self, state: &ToolbarState, out_vertices: &mut Vec<Vertex>, out_indices: &mut Vec<u32>) {
        push_rect(self.bar_rect.0, self.bar_rect.1, COLOR_BAR_BG, out_vertices, out_indices);

        for (i, rect) in self.button_rects.iter().enumerate() {
            if SEPARATOR_BEFORE.contains(&i) {
                let x = rect.0.x - BUTTON_GAP / 2.0;
                push_rect(
                    Vec2::new(x - 1.0, rect.0.y + 10.0),
                    Vec2::new(2.0, BUTTON_SIZE - 20.0),
                    COLOR_SEPARATOR,
                    out_vertices,
                    out_indices,
                );
            }

            let (active, glyph_action) = match &ENTRIES[i] {
                Entry::Direct(action) => (is_active(*action, state), *action),
                Entry::Group(actions) => {
                    (self.open_group == Some(i) || actions.iter().any(|a| is_active(*a, state)), actions[0])
                }
            };
            let color = if active { COLOR_BUTTON_ACTIVE } else { COLOR_BUTTON_IDLE };
            push_rect(rect.0, rect.1, color, out_vertices, out_indices);
            draw_glyph(glyph_action, *rect, state, out_vertices, out_indices);
            if matches!(ENTRIES[i], Entry::Group(_)) {
                // Small triangle bottom-right of a group trigger, marking
                // it as "taps open more options" rather than a direct action.
                let corner = rect.0 + rect.1 - Vec2::splat(9.0);
                push_line(corner, corner + Vec2::new(7.0, 0.0), 2.5, COLOR_EXPAND_BADGE, out_vertices, out_indices);
                push_line(corner, corner + Vec2::new(0.0, 7.0), 2.5, COLOR_EXPAND_BADGE, out_vertices, out_indices);
                push_line(corner + Vec2::new(7.0, 0.0), corner + Vec2::new(0.0, 7.0), 2.5, COLOR_EXPAND_BADGE, out_vertices, out_indices);
            }
        }

        if let Some(gi) = self.open_group {
            if let Entry::Group(actions) = &ENTRIES[gi] {
                let flyout = self.flyout_rect(gi);
                push_rect(flyout.0, flyout.1, COLOR_BAR_BG, out_vertices, out_indices);
                for (rect, action) in self.flyout_child_rects(gi).into_iter().zip(*actions) {
                    let color = if is_active(*action, state) { COLOR_BUTTON_ACTIVE } else { COLOR_BUTTON_IDLE };
                    push_rect(rect.0, rect.1, color, out_vertices, out_indices);
                    draw_glyph(*action, rect, state, out_vertices, out_indices);
                }
            }
        }

        self.render_page_dots(state, out_vertices, out_indices);
    }

    /// Name of whatever the mouse is resting on (a bar button, a flyout
    /// button or a page dot) plus the rect to put the tooltip above. Only
    /// the mouse hovers — a finger/stylus never shows these, it just taps.
    fn hover_target(&self, point: Vec2, state: &ToolbarState) -> Option<(String, (Vec2, Vec2))> {
        if let Some(gi) = self.open_group {
            if let Entry::Group(actions) = &ENTRIES[gi] {
                for (rect, action) in self.flyout_child_rects(gi).into_iter().zip(*actions) {
                    if rect_contains(rect, point) {
                        return Some((action_label(*action, state).to_string(), rect));
                    }
                }
            }
        }
        let dots = self.page_dot_centers(state.page_count);
        if let Some(i) = dots.iter().position(|c| (point.x - c.x).abs() <= PAGE_DOT_GAP / 2.0 && (point.y - c.y).abs() <= PAGE_DOT_ZONE / 2.0) {
            let c = dots[i];
            return Some((trt("Sayfa {}", &[&(i + 1)]), (c - Vec2::splat(6.0), Vec2::splat(12.0))));
        }
        let i = self.button_rects.iter().position(|r| rect_contains(*r, point))?;
        let label = match &ENTRIES[i] {
            Entry::Direct(action) => action_label(*action, state).to_string(),
            Entry::Group(_) => group_label(i).to_string(),
        };
        let mut rect = self.button_rects[i];
        // An open flyout sits right above the bar — lift the tooltip over
        // it instead of covering its buttons.
        if let Some(gi) = self.open_group {
            let (fpos, _) = self.flyout_rect(gi);
            rect.0.y = fpos.y;
            rect.1.y = 0.0;
        }
        Some((label, rect))
    }

    /// Draws the hovered button's name in a small dark label above it.
    #[allow(clippy::too_many_arguments)]
    pub fn render_tooltip(
        &self,
        point: Vec2,
        state: &ToolbarState,
        screen_size: Vec2,
        font: &FontAtlas,
        out_vertices: &mut Vec<Vertex>,
        out_indices: &mut Vec<u32>,
        glyph_vertices: &mut Vec<GlyphVertex>,
        glyph_indices: &mut Vec<u32>,
    ) {
        let Some((label, (pos, size))) = self.hover_target(point, state) else { return };
        let text_h = 18.0;
        let pad = Vec2::new(10.0, 6.0);
        let box_size = Vec2::new(font.measure(&label, text_h), text_h * 1.3) + pad * 2.0;
        let cx = pos.x + size.x / 2.0;
        let x = (cx - box_size.x / 2.0).clamp(4.0, (screen_size.x - box_size.x - 4.0).max(4.0));
        let y = (pos.y - TOOLTIP_GAP - box_size.y).max(4.0);
        push_rect(Vec2::new(x, y) - Vec2::ONE, box_size + Vec2::splat(2.0), COLOR_TOOLTIP_BORDER, out_vertices, out_indices);
        push_rect(Vec2::new(x, y), box_size, COLOR_TOOLTIP_BG, out_vertices, out_indices);
        font.push_text(&label, Vec2::new(x, y) + pad, text_h, COLOR_GLYPH, glyph_vertices, glyph_indices);
    }

    /// A small row of dots above the page-nav buttons — the only "which
    /// page am I on" indicator, since this app has no text renderer yet.
    fn render_page_dots(&self, state: &ToolbarState, out_vertices: &mut Vec<Vertex>, out_indices: &mut Vec<u32>) {
        if state.page_count <= 1 {
            return;
        }
        for (i, c) in self.page_dot_centers(state.page_count).into_iter().enumerate() {
            let color = if i == state.page_index { COLOR_BUTTON_ACTIVE } else { COLOR_BUTTON_IDLE };
            push_circle(c, 6.0, color, 12, out_vertices, out_indices);
        }
    }
}

fn is_active(action: ToolbarAction, state: &ToolbarState) -> bool {
    match action {
        ToolbarAction::SelectTool(t) => t == state.active_tool,
        ToolbarAction::ToggleZone => state.zone_enabled,
        ToolbarAction::ToggleRuler => state.ruler_visible,
        ToolbarAction::ToggleSetSquare => state.setsquare_visible,
        ToolbarAction::ToggleProtractor => state.protractor_visible,
        ToolbarAction::ToggleCalculator => state.calculator_visible,
        ToolbarAction::ToggleStopwatch => state.stopwatch_visible,
        ToolbarAction::ToggleDice => state.dice_visible,
        ToolbarAction::ToggleSpotlight => state.spotlight_visible,
        ToolbarAction::ToggleMagnifier => state.magnifier_visible,
        ToolbarAction::ToggleTextBox => state.textbox_visible,
        ToolbarAction::ToggleGraph => state.graph_visible,
        ToolbarAction::ToggleSolid => state.solid_visible,
        ToolbarAction::TogglePeriodic => state.periodic_visible,
        ToolbarAction::ToggleAtom => state.atom_visible,
        ToolbarAction::ToggleMolecule => state.molecule_visible,
        ToolbarAction::ToggleReaction => state.reaction_visible,
        ToolbarAction::ToggleLab => state.lab_visible,
        ToolbarAction::ToggleGas => state.gas_visible,
        ToolbarAction::ToggleMotion => state.motion_visible,
        ToolbarAction::ToggleForce => state.force_visible,
        ToolbarAction::ToggleCircuit => state.circuit_visible,
        ToolbarAction::ToggleOptics => state.optics_visible,
        ToolbarAction::ToggleWaves => state.waves_visible,
        ToolbarAction::ToggleEarth => state.earth_visible,
        ToolbarAction::ToggleTopo => state.topo_visible,
        ToolbarAction::ToggleMoon => state.moon_visible,
        ToolbarAction::ToggleCoords => state.coords_visible,
        ToolbarAction::ToggleClimate => state.climate_visible,
        ToolbarAction::TogglePopulation => state.population_visible,
        ToolbarAction::ToggleBlankMap => state.blankmap_visible,
        ToolbarAction::ToggleAsk => state.ask_visible,
        ToolbarAction::CropToPage => state.crop_armed,
        ToolbarAction::NewBoard => state.new_board_armed,
        ToolbarAction::DeletePage => state.delete_page_armed,
        ToolbarAction::OpenFile => state.opener_visible,
        ToolbarAction::ToggleAbout => state.about_visible,
        _ => false,
    }
}

/// Tooltip name of a button (same words the user guide uses).
fn action_label(action: ToolbarAction, state: &ToolbarState) -> &'static str {
    match action {
        ToolbarAction::SelectTool(Tool::Pen) => "Kalem",
        ToolbarAction::SelectTool(Tool::Hand) => "El (kaydır)",
        ToolbarAction::SelectTool(Tool::Eraser) => match state.eraser_mode {
            EraserMode::Area => "Silgi · tekrar dokun: nesne silgisi",
            EraserMode::Object => "Nesne silgisi · tekrar dokun: silgi",
        },
        ToolbarAction::SelectTool(Tool::Compass) => "Pergel",
        ToolbarAction::CycleBrush => match state.brush_type {
            BrushType::Ballpoint => "Kalem türü: tükenmez",
            BrushType::Calligraphy => "Kalem türü: kaligrafi",
            BrushType::Highlighter => "Kalem türü: fosforlu",
            BrushType::LaserPointer => "Kalem türü: lazer işaretçi",
        },
        ToolbarAction::CycleColor => "Renk",
        ToolbarAction::Undo => "Geri al",
        ToolbarAction::Redo => "Yinele",
        ToolbarAction::Clear => "Temizle",
        ToolbarAction::ToggleZone => "Çift bölge",
        ToolbarAction::ToggleRuler => "Cetvel",
        ToolbarAction::ToggleSetSquare => "Gönye",
        ToolbarAction::ToggleProtractor => "İletki",
        ToolbarAction::ToggleCalculator => "Hesap makinesi",
        ToolbarAction::ToggleStopwatch => "Kronometre",
        ToolbarAction::ToggleDice => "Zar",
        ToolbarAction::ToggleSpotlight => "Spot ışığı",
        ToolbarAction::ToggleMagnifier => "Büyüteç",
        ToolbarAction::ToggleTextBox => "Metin",
        ToolbarAction::ToggleGraph => "Fonksiyon grafiği",
        ToolbarAction::ToggleSolid => "3D cisim ve kesit",
        ToolbarAction::TogglePeriodic => "Periyodik tablo",
        ToolbarAction::ToggleAtom => "Atom modeli",
        ToolbarAction::ToggleMolecule => "Molekül",
        ToolbarAction::ToggleReaction => "Tepkime denkleştirme",
        ToolbarAction::ToggleLab => "Laboratuvar",
        ToolbarAction::ToggleGas => "Gaz yasaları",
        ToolbarAction::ToggleMotion => "Atış hareketi",
        ToolbarAction::ToggleForce => "Kuvvet ve vektörler",
        ToolbarAction::ToggleCircuit => "Elektrik devresi",
        ToolbarAction::ToggleOptics => "Optik",
        ToolbarAction::ToggleWaves => "Dalgalar ve titreşim",
        ToolbarAction::ToggleEarth => "Dünya'nın hareketleri",
        ToolbarAction::ToggleTopo => "Harita ve topoğrafya",
        ToolbarAction::ToggleMoon => "Ay'ın hareketleri",
        ToolbarAction::ToggleCoords => "Koordinat ve yerel saat",
        ToolbarAction::ToggleClimate => "İklim grafikleri",
        ToolbarAction::TogglePopulation => "Nüfus piramidi",
        ToolbarAction::ToggleBlankMap => "Dilsiz harita",
        ToolbarAction::ToggleAsk => "Sor (yapay zekâ)",
        ToolbarAction::OpenBrowser => "EBA'yı tarayıcıda aç",
        ToolbarAction::CaptureScreen => "Ekranı tahtaya al",
        ToolbarAction::CropToPage => "PDF alanını yeni sayfaya al",
        ToolbarAction::CycleBackground => "Zemin",
        ToolbarAction::PrevPage => "Önceki sayfa",
        ToolbarAction::NextPage => "Sonraki sayfa",
        ToolbarAction::GoToPage(_) => "Sayfa",
        ToolbarAction::DeletePage => "Bu sayfayı sil",
        ToolbarAction::ExportPdf => "PDF olarak kaydet",
        ToolbarAction::MinimizeToDesktop => "Masaüstüne dön",
        ToolbarAction::NewBoard => "Yeni tahta",
        ToolbarAction::OpenFile => "Aç",
        ToolbarAction::ToggleAbout => "Hakkında",
    }
}

/// Tooltip name of a group trigger (index into `ENTRIES`).
fn group_label(index: usize) -> &'static str {
    let Entry::Group(actions) = &ENTRIES[index] else { return "" };
    match actions[0] {
        ToolbarAction::ToggleRuler => "Geometri: cetvel, gönye, iletki",
        ToolbarAction::ToggleCalculator => "Etkinlik: hesap makinesi, kronometre, zar",
        ToolbarAction::ToggleSpotlight => "Odak: spot ışığı, büyüteç",
        ToolbarAction::TogglePeriodic => "Kimya",
        ToolbarAction::ToggleMotion => "Fizik",
        ToolbarAction::ToggleEarth => "Coğrafya",
        _ => "Sayfa ve dosya",
    }
}

fn row_content_width(count: usize) -> f32 {
    BUTTON_SIZE * count as f32 + BUTTON_GAP * (count as f32 - 1.0)
}

fn rect_contains((top_left, size): (Vec2, Vec2), point: Vec2) -> bool {
    point.x >= top_left.x
        && point.x <= top_left.x + size.x
        && point.y >= top_left.y
        && point.y <= top_left.y + size.y
}

fn draw_glyph(
    action: ToolbarAction,
    (top_left, size): (Vec2, Vec2),
    state: &ToolbarState,
    out_vertices: &mut Vec<Vertex>,
    out_indices: &mut Vec<u32>,
) {
    let center = top_left + size / 2.0;
    let r = size.x * 0.28;
    match action {
        ToolbarAction::SelectTool(Tool::Pen) => {
            let a = center + Vec2::new(-r, r);
            let b = center + Vec2::new(r, -r);
            push_line(a, b, 5.0, COLOR_GLYPH, out_vertices, out_indices);
            push_circle(b, 4.0, COLOR_GLYPH, 12, out_vertices, out_indices);
        }
        ToolbarAction::SelectTool(Tool::Hand) => {
            push_line(center + Vec2::new(-r, 0.0), center + Vec2::new(r, 0.0), 5.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center + Vec2::new(0.0, -r), center + Vec2::new(0.0, r), 5.0, COLOR_GLYPH, out_vertices, out_indices);
            push_circle(center, 5.0, COLOR_GLYPH, 12, out_vertices, out_indices);
        }
        ToolbarAction::SelectTool(Tool::Eraser) => {
            push_rect(center - Vec2::splat(r * 0.55), Vec2::splat(r * 1.1), COLOR_GLYPH, out_vertices, out_indices);
            match state.eraser_mode {
                // Area mode: a dashed-looking ring (short arc segments)
                // around the eraser block, hinting "only this radius".
                EraserMode::Area => {
                    for i in 0..8 {
                        if i % 2 == 0 {
                            continue;
                        }
                        let theta = i as f32 / 8.0 * std::f32::consts::TAU;
                        let dir = Vec2::new(theta.cos(), theta.sin());
                        push_line(center + dir * (r * 0.85), center + dir * r, 2.5, COLOR_GLYPH, out_vertices, out_indices);
                    }
                }
                // Object mode: a solid outline box around the eraser
                // block, hinting "whole object".
                EraserMode::Object => {
                    let outline = [COLOR_GLYPH[0], COLOR_GLYPH[1], COLOR_GLYPH[2], 0.5];
                    let s = r * 1.7;
                    let t = 2.5;
                    push_rect(center + Vec2::new(-s / 2.0, -s / 2.0), Vec2::new(s, t), outline, out_vertices, out_indices);
                    push_rect(center + Vec2::new(-s / 2.0, s / 2.0 - t), Vec2::new(s, t), outline, out_vertices, out_indices);
                    push_rect(center + Vec2::new(-s / 2.0, -s / 2.0), Vec2::new(t, s), outline, out_vertices, out_indices);
                    push_rect(center + Vec2::new(s / 2.0 - t, -s / 2.0), Vec2::new(t, s), outline, out_vertices, out_indices);
                }
            }
        }
        ToolbarAction::SelectTool(Tool::Compass) => {
            // A drafting compass: two legs meeting at a pivot dot, one leg
            // tipped with a small point.
            let pivot = center + Vec2::new(0.0, -r * 0.8);
            let leg_a_end = center + Vec2::new(-r * 0.7, r * 0.8);
            let leg_b_end = center + Vec2::new(r * 0.7, r * 0.8);
            push_line(pivot, leg_a_end, 3.5, COLOR_GLYPH, out_vertices, out_indices);
            push_line(pivot, leg_b_end, 3.5, COLOR_GLYPH, out_vertices, out_indices);
            push_circle(pivot, 3.0, COLOR_GLYPH, 10, out_vertices, out_indices);
            push_circle(leg_a_end, 2.0, COLOR_GLYPH, 8, out_vertices, out_indices);
        }
        ToolbarAction::CycleBrush => draw_brush_glyph(state.brush_type, center, r, out_vertices, out_indices),
        ToolbarAction::CycleColor => {
            push_circle(center, r * 0.75, state.color, 20, out_vertices, out_indices);
        }
        ToolbarAction::Undo => {
            // Left-pointing chevron ("<") — simplest arrow without a font.
            let c = if state.can_undo { COLOR_GLYPH } else { COLOR_GLYPH_DISABLED };
            push_line(center + Vec2::new(r * 0.5, -r), center + Vec2::new(-r * 0.5, 0.0), 5.0, c, out_vertices, out_indices);
            push_line(center + Vec2::new(-r * 0.5, 0.0), center + Vec2::new(r * 0.5, r), 5.0, c, out_vertices, out_indices);
        }
        ToolbarAction::Redo => {
            // Mirror of Undo (">").
            let c = if state.can_redo { COLOR_GLYPH } else { COLOR_GLYPH_DISABLED };
            push_line(center + Vec2::new(-r * 0.5, -r), center + Vec2::new(r * 0.5, 0.0), 5.0, c, out_vertices, out_indices);
            push_line(center + Vec2::new(r * 0.5, 0.0), center + Vec2::new(-r * 0.5, r), 5.0, c, out_vertices, out_indices);
        }
        ToolbarAction::NewBoard => {
            // A blank sheet with a "+" in it.
            let (w, h) = (r * 1.3, r * 1.8);
            let tl = center - Vec2::new(w / 2.0, h / 2.0);
            push_line(tl, tl + Vec2::new(w, 0.0), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(tl + Vec2::new(w, 0.0), tl + Vec2::new(w, h), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(tl + Vec2::new(w, h), tl + Vec2::new(0.0, h), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(tl + Vec2::new(0.0, h), tl, 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center - Vec2::new(r * 0.4, 0.0), center + Vec2::new(r * 0.4, 0.0), 3.5, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center - Vec2::new(0.0, r * 0.4), center + Vec2::new(0.0, r * 0.4), 3.5, COLOR_GLYPH, out_vertices, out_indices);
        }
        // Page dots are drawn by `render_page_dots`, never as a button.
        ToolbarAction::GoToPage(_) => {}
        ToolbarAction::DeletePage => {
            // A sheet with an "×" in it.
            let (w, h) = (r * 1.3, r * 1.8);
            let tl = center - Vec2::new(w / 2.0, h / 2.0);
            push_line(tl, tl + Vec2::new(w, 0.0), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(tl + Vec2::new(w, 0.0), tl + Vec2::new(w, h), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(tl + Vec2::new(w, h), tl + Vec2::new(0.0, h), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(tl + Vec2::new(0.0, h), tl, 3.0, COLOR_GLYPH, out_vertices, out_indices);
            let d = r * 0.32;
            push_line(center - Vec2::splat(d), center + Vec2::splat(d), 3.5, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center + Vec2::new(-d, d), center + Vec2::new(d, -d), 3.5, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::OpenFile => {
            // A folder: body outline with a tab on its top-left.
            let (w, h) = (r * 1.9, r * 1.4);
            let tl = center - Vec2::new(w / 2.0, h / 2.0 - r * 0.15);
            let tab = tl + Vec2::new(w * 0.4, 0.0);
            push_line(tl - Vec2::new(0.0, r * 0.3), tab + Vec2::new(-r * 0.15, -r * 0.3), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(tab + Vec2::new(-r * 0.15, -r * 0.3), tab, 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(tl - Vec2::new(0.0, r * 0.3), tl + Vec2::new(0.0, h), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(tab, tl + Vec2::new(w, 0.0), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(tl + Vec2::new(w, 0.0), tl + Vec2::new(w, h), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(tl + Vec2::new(w, h), tl + Vec2::new(0.0, h), 3.0, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::Clear => {
            push_line(center + Vec2::new(-r, -r), center + Vec2::new(r, r), 5.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center + Vec2::new(-r, r), center + Vec2::new(r, -r), 5.0, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::ToggleZone => {
            let gap = 3.0;
            let half_w = r * 0.85;
            push_rect(center + Vec2::new(-half_w, -r), Vec2::new(half_w - gap, r * 2.0), COLOR_GLYPH, out_vertices, out_indices);
            let outline_color = [COLOR_GLYPH[0], COLOR_GLYPH[1], COLOR_GLYPH[2], 0.35];
            push_rect(center + Vec2::new(gap, -r), Vec2::new(half_w - gap, r * 2.0), outline_color, out_vertices, out_indices);
        }
        ToolbarAction::ToggleRuler => {
            // A tilted ruler: a rect with a few tick marks.
            let w = r * 1.7;
            let h = r * 0.6;
            push_rect(center - Vec2::new(w / 2.0, h / 2.0), Vec2::new(w, h), COLOR_GLYPH, out_vertices, out_indices);
            let tick_color = [0.15, 0.15, 0.18, 0.8];
            for i in 0..4 {
                let x = center.x - w / 2.0 + w * (i as f32 + 1.0) / 5.0;
                push_line(Vec2::new(x, center.y - h / 2.0), Vec2::new(x, center.y), 1.5, tick_color, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleSetSquare => {
            // A little right triangle.
            let a = center + Vec2::new(-r, r);
            let b = center + Vec2::new(r, r);
            let c = center + Vec2::new(-r, -r);
            push_line(a, b, 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(a, c, 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(b, c, 3.0, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::ToggleProtractor => {
            // A small half-circle (dome) over a flat baseline.
            const ARC_STEPS: usize = 8;
            for i in 0..ARC_STEPS {
                let t0 = i as f32 / ARC_STEPS as f32 * std::f32::consts::PI;
                let t1 = (i + 1) as f32 / ARC_STEPS as f32 * std::f32::consts::PI;
                let p0 = center + Vec2::new(t0.cos(), -t0.sin()) * r;
                let p1 = center + Vec2::new(t1.cos(), -t1.sin()) * r;
                push_line(p0, p1, 3.0, COLOR_GLYPH, out_vertices, out_indices);
            }
            push_line(center + Vec2::new(-r, 0.0), center + Vec2::new(r, 0.0), 3.0, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::ToggleCalculator => {
            // A little calculator body: outline, a display line near the
            // top, and a 2x2 grid of key dots below.
            let w = r * 1.5;
            let h = r * 1.9;
            let top_left = center - Vec2::new(w / 2.0, h / 2.0);
            let t = 2.0;
            push_rect(top_left, Vec2::new(w, t), COLOR_GLYPH, out_vertices, out_indices);
            push_rect(top_left + Vec2::new(0.0, h - t), Vec2::new(w, t), COLOR_GLYPH, out_vertices, out_indices);
            push_rect(top_left, Vec2::new(t, h), COLOR_GLYPH, out_vertices, out_indices);
            push_rect(top_left + Vec2::new(w - t, 0.0), Vec2::new(t, h), COLOR_GLYPH, out_vertices, out_indices);
            push_rect(top_left + Vec2::new(t, t * 1.5), Vec2::new(w - t * 2.0, h * 0.22), [0.55, 0.95, 0.65, 0.9], out_vertices, out_indices);
            for row in 0..2 {
                for col in 0..2 {
                    let x = top_left.x + w * (0.28 + col as f32 * 0.44);
                    let y = top_left.y + h * (0.62 + row as f32 * 0.3);
                    push_circle(Vec2::new(x, y), 1.6, COLOR_GLYPH, 8, out_vertices, out_indices);
                }
            }
        }
        ToolbarAction::ToggleStopwatch => {
            // A stopwatch: circle body, a top knob, and a hand pointing to
            // ~2 o'clock (mid-count, not 12, so it doesn't read as a plain
            // clock).
            push_line(center + Vec2::new(-r * 0.35, -r * 1.15), center + Vec2::new(r * 0.35, -r * 1.15), 2.5, COLOR_GLYPH, out_vertices, out_indices);
            for i in 0..24 {
                let theta = i as f32 / 24.0 * std::f32::consts::TAU;
                let theta1 = (i + 1) as f32 / 24.0 * std::f32::consts::TAU;
                let p0 = center + Vec2::new(theta.cos(), theta.sin()) * r;
                let p1 = center + Vec2::new(theta1.cos(), theta1.sin()) * r;
                push_line(p0, p1, 2.0, COLOR_GLYPH, out_vertices, out_indices);
            }
            push_line(center, center + Vec2::new(r * 0.6, -r * 0.5), 2.0, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::ToggleDice => {
            let s = r * 1.6;
            push_rect(center - Vec2::splat(s / 2.0), Vec2::splat(s), COLOR_GLYPH, out_vertices, out_indices);
            let pip_color = [0.15, 0.15, 0.18, 1.0];
            for &(fx, fy) in &[(0.25, 0.25), (0.75, 0.25), (0.5, 0.5), (0.25, 0.75), (0.75, 0.75)] {
                push_circle(center + Vec2::new((fx - 0.5) * s, (fy - 0.5) * s), 1.8, pip_color, 8, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleSpotlight => {
            // A bright dot inside a dashed ring — "light in the dark".
            for i in 0..12 {
                if i % 2 == 0 {
                    continue;
                }
                let theta = i as f32 / 12.0 * std::f32::consts::TAU;
                let theta1 = (i + 1) as f32 / 12.0 * std::f32::consts::TAU;
                let p0 = center + Vec2::new(theta.cos(), theta.sin()) * r;
                let p1 = center + Vec2::new(theta1.cos(), theta1.sin()) * r;
                push_line(p0, p1, 2.5, COLOR_GLYPH, out_vertices, out_indices);
            }
            push_circle(center, r * 0.35, COLOR_GLYPH, 14, out_vertices, out_indices);
        }
        ToolbarAction::ToggleMagnifier => {
            // Classic magnifying glass: ring + a handle at ~4-5 o'clock.
            let lens_center = center + Vec2::new(-r * 0.15, -r * 0.15);
            for i in 0..20 {
                let theta = i as f32 / 20.0 * std::f32::consts::TAU;
                let theta1 = (i + 1) as f32 / 20.0 * std::f32::consts::TAU;
                let p0 = lens_center + Vec2::new(theta.cos(), theta.sin()) * (r * 0.6);
                let p1 = lens_center + Vec2::new(theta1.cos(), theta1.sin()) * (r * 0.6);
                push_line(p0, p1, 2.5, COLOR_GLYPH, out_vertices, out_indices);
            }
            let handle_dir = Vec2::new(1.0, 1.0).normalize();
            push_line(
                lens_center + handle_dir * (r * 0.6),
                lens_center + handle_dir * (r * 1.25),
                3.0,
                COLOR_GLYPH,
                out_vertices,
                out_indices,
            );
        }
        ToolbarAction::ToggleTextBox => {
            // A bold "A" — the universal text-tool glyph.
            push_line(center + Vec2::new(0.0, -r), center + Vec2::new(-r * 0.8, r), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center + Vec2::new(0.0, -r), center + Vec2::new(r * 0.8, r), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center + Vec2::new(-r * 0.4, r * 0.15), center + Vec2::new(r * 0.4, r * 0.15), 2.5, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::ToggleGraph => {
            // Corner axes (an "L" with the origin bottom-left) and a
            // parabola to its right — reads as "graph", not a trident.
            let origin = center + Vec2::new(-r * 0.85, r * 0.8);
            push_line(origin, origin + Vec2::new(r * 1.9, 0.0), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(origin, origin + Vec2::new(0.0, -r * 1.8), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            const STEPS: usize = 10;
            let point = |i: usize| {
                let t = i as f32 / STEPS as f32 * 2.0 - 1.0;
                // Screen y grows downward: vertex low, arms up.
                center + Vec2::new(r * 0.25 + t * r * 0.6, r * 0.45 - t * t * r * 1.35)
            };
            for i in 0..STEPS {
                push_line(point(i), point(i + 1), 2.5, COLOR_GLYPH, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleSolid => {
            // A wireframe cube in oblique view, back edges thinner.
            let s = r * 1.15;
            let o = Vec2::new(r * 0.45, -r * 0.45);
            let front = center + Vec2::new(-s / 2.0 - o.x / 2.0, -s / 2.0 - o.y / 2.0);
            let back = front + o;
            let corners = |tl: Vec2| [tl, tl + Vec2::new(s, 0.0), tl + Vec2::new(s, s), tl + Vec2::new(0.0, s)];
            let (f, b) = (corners(front), corners(back));
            for i in 0..4 {
                push_line(b[i], b[(i + 1) % 4], 1.2, COLOR_GLYPH, out_vertices, out_indices);
                push_line(f[i], b[i], 1.6, COLOR_GLYPH, out_vertices, out_indices);
            }
            for i in 0..4 {
                push_line(f[i], f[(i + 1) % 4], 2.2, COLOR_GLYPH, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleAsk => {
            // A speech bubble with a question mark.
            let (w, h) = (r * 1.9, r * 1.35);
            let tl = center + Vec2::new(-w / 2.0, -r * 0.95);
            let corners = [tl, tl + Vec2::new(w, 0.0), tl + Vec2::new(w, h), tl + Vec2::new(0.0, h)];
            for i in 0..4 {
                push_line(corners[i], corners[(i + 1) % 4], 2.0, COLOR_GLYPH, out_vertices, out_indices);
            }
            let tail = tl + Vec2::new(w * 0.25, h);
            push_line(tail, tail + Vec2::new(-r * 0.15, r * 0.55), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(tail + Vec2::new(-r * 0.15, r * 0.55), tail + Vec2::new(r * 0.45, 0.0), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            // "?": a hook from a few arc segments, then the dot.
            let q = tl + Vec2::new(w / 2.0, h * 0.36);
            const STEPS: usize = 8;
            let arc = |i: usize| {
                let t = std::f32::consts::PI * (1.0 + 1.25 * i as f32 / STEPS as f32);
                q + Vec2::new(t.cos(), t.sin()) * r * 0.26
            };
            for i in 0..STEPS {
                push_line(arc(i), arc(i + 1), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            }
            let end = arc(STEPS);
            push_line(end, Vec2::new(q.x, q.y + r * 0.3), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_circle(Vec2::new(q.x, q.y + r * 0.5), 1.6, COLOR_GLYPH, 8, out_vertices, out_indices);
        }
        ToolbarAction::OpenBrowser => {
            // A globe: circle outline + one vertical + two horizontal
            // "meridian/parallel" lines, the universal browser glyph.
            const STEPS: usize = 20;
            for i in 0..STEPS {
                let t0 = i as f32 / STEPS as f32 * std::f32::consts::TAU;
                let t1 = (i + 1) as f32 / STEPS as f32 * std::f32::consts::TAU;
                let p0 = center + Vec2::new(t0.cos(), t0.sin()) * r;
                let p1 = center + Vec2::new(t1.cos(), t1.sin()) * r;
                push_line(p0, p1, 2.0, COLOR_GLYPH, out_vertices, out_indices);
            }
            push_line(center + Vec2::new(0.0, -r), center + Vec2::new(0.0, r), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center + Vec2::new(-r * 0.7, -r * 0.4), center + Vec2::new(r * 0.7, -r * 0.4), 1.5, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center + Vec2::new(-r * 0.7, r * 0.4), center + Vec2::new(r * 0.7, r * 0.4), 1.5, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::CaptureScreen => {
            // Viewfinder corners around a dot — "take what's on screen".
            let (w, h, l) = (r * 1.9, r * 1.5, r * 0.5);
            let tl = center - Vec2::new(w / 2.0, h / 2.0);
            for (corner, dx, dy) in [
                (tl, 1.0, 1.0),
                (tl + Vec2::new(w, 0.0), -1.0, 1.0),
                (tl + Vec2::new(0.0, h), 1.0, -1.0),
                (tl + Vec2::new(w, h), -1.0, -1.0),
            ] {
                push_line(corner, corner + Vec2::new(dx * l, 0.0), 3.0, COLOR_GLYPH, out_vertices, out_indices);
                push_line(corner, corner + Vec2::new(0.0, dy * l), 3.0, COLOR_GLYPH, out_vertices, out_indices);
            }
            push_circle(center, r * 0.3, COLOR_GLYPH, 14, out_vertices, out_indices);
        }
        ToolbarAction::TogglePeriodic => {
            // The table's silhouette: tall outer columns, a low middle,
            // and the f-block strip below.
            let u = r * 0.36;
            let tl = center + Vec2::new(-r * 1.15, -r * 1.0);
            let cells: [(f32, f32); 12] = [
                (0.0, 0.0), (0.0, 1.0), (0.0, 2.0), (1.0, 1.0), (1.0, 2.0),
                (2.0, 2.0), (3.0, 2.0), (4.0, 2.0),
                (5.0, 0.0), (5.0, 1.0), (5.0, 2.0), (4.0, 1.0),
            ];
            for (cx, cy) in cells {
                push_rect(tl + Vec2::new(cx * u * 1.2, cy * u * 1.2), Vec2::splat(u), COLOR_GLYPH, out_vertices, out_indices);
            }
            push_rect(tl + Vec2::new(u * 1.2, u * 4.0), Vec2::new(u * 4.6, u * 0.8), COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::ToggleMotion => {
            // A ball's dotted arc over the ground, the ball at its end.
            let ground = center.y + r * 0.85;
            push_line(Vec2::new(center.x - r * 1.1, ground), Vec2::new(center.x + r * 1.1, ground), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            for k in 0..6 {
                let s = k as f32 / 5.0;
                let x = center.x - r * 0.95 + s * r * 1.7;
                let y = ground - r * 0.15 - 4.0 * s * (1.0 - s) * r * 1.35;
                push_circle(Vec2::new(x, y), if k == 5 { r * 0.26 } else { 1.8 }, COLOR_GLYPH, 10, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleWaves => {
            // A sine wave.
            const STEPS: usize = 20;
            let pt = |k: usize| {
                let u = k as f32 / STEPS as f32;
                center + Vec2::new((u - 0.5) * r * 2.2, -(u * std::f32::consts::TAU * 1.5).sin() * r * 0.6)
            };
            for k in 0..STEPS {
                push_line(pt(k), pt(k + 1), 2.2, COLOR_GLYPH, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleEarth => {
            // A globe: outline, tilted axis, equator and a lit half.
            let (s, c) = (0.41f32.sin(), 0.41f32.cos());
            let axis = Vec2::new(s, -c);
            let eq = Vec2::new(c, s);
            const N: usize = 20;
            for k in 0..N {
                let a0 = k as f32 / N as f32 * std::f32::consts::TAU;
                let a1 = (k + 1) as f32 / N as f32 * std::f32::consts::TAU;
                push_line(center + Vec2::new(a0.cos(), a0.sin()) * r * 0.85, center + Vec2::new(a1.cos(), a1.sin()) * r * 0.85, 2.0, COLOR_GLYPH, out_vertices, out_indices);
            }
            push_line(center - axis * r * 1.2, center + axis * r * 1.2, 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center - eq * r * 0.85, center + eq * r * 0.85, 1.6, COLOR_GLYPH, out_vertices, out_indices);
            for k in 0..=N / 2 {
                let a = std::f32::consts::FRAC_PI_2 + k as f32 / (N / 2) as f32 * std::f32::consts::PI;
                push_circle(center + Vec2::new(a.cos(), a.sin()) * r * 0.62, 1.4, COLOR_GLYPH, 6, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleBlankMap => {
            // A folded map: three panels in a zigzag with a pin.
            let (w, h) = (r * 0.7, r * 0.85);
            let xs = [center.x - r * 1.05, center.x - r * 0.35, center.x + r * 0.35, center.x + r * 1.05];
            let ys = [center.y - h, center.y - h + r * 0.25, center.y - h, center.y - h + r * 0.25];
            for k in 0..4 {
                push_line(Vec2::new(xs[k], ys[k]), Vec2::new(xs[k], ys[k] + 2.0 * h - r * 0.1), 1.8, COLOR_GLYPH, out_vertices, out_indices);
                if k < 3 {
                    push_line(Vec2::new(xs[k], ys[k]), Vec2::new(xs[k + 1], ys[k + 1]), 1.8, COLOR_GLYPH, out_vertices, out_indices);
                    push_line(Vec2::new(xs[k], ys[k] + 2.0 * h - r * 0.1), Vec2::new(xs[k + 1], ys[k + 1] + 2.0 * h - r * 0.1), 1.8, COLOR_GLYPH, out_vertices, out_indices);
                }
            }
            let _ = w;
            push_circle(center + Vec2::new(-r * 0.05, -r * 0.05), r * 0.2, COLOR_GLYPH, 12, out_vertices, out_indices);
        }
        ToolbarAction::TogglePopulation => {
            // A pyramid of bars around a center line.
            for k in 0..5 {
                let w = r * (1.0 - k as f32 * 0.18);
                let y = center.y + r * 0.85 - k as f32 * r * 0.4;
                push_rect(Vec2::new(center.x - w, y - r * 0.3), Vec2::new(w * 2.0, r * 0.3), COLOR_GLYPH, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleClimate => {
            // Precipitation bars under a temperature curve.
            let base = center.y + r * 0.9;
            for (k, h) in [0.9f32, 0.55, 0.3, 0.5, 0.85].iter().enumerate() {
                let x = center.x - r * 0.95 + k as f32 * r * 0.42;
                push_rect(Vec2::new(x, base - r * h), Vec2::new(r * 0.3, r * h), COLOR_GLYPH, out_vertices, out_indices);
            }
            const N: usize = 12;
            let pt = |k: usize| {
                let u = k as f32 / N as f32;
                center + Vec2::new((u - 0.5) * r * 2.1, -r * 0.35 - (u * std::f32::consts::PI).sin() * r * 0.55)
            };
            for k in 0..N {
                push_line(pt(k), pt(k + 1), 2.2, COLOR_GLYPH, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleCoords => {
            // A globe grid: outline, two parallels, a meridian ellipse.
            const N: usize = 20;
            let ring = |k: usize, sx: f32| {
                let a = k as f32 / N as f32 * std::f32::consts::TAU;
                center + Vec2::new(a.cos() * r * 0.9 * sx, a.sin() * r * 0.9)
            };
            for k in 0..N {
                push_line(ring(k, 1.0), ring(k + 1, 1.0), 2.0, COLOR_GLYPH, out_vertices, out_indices);
                push_line(ring(k, 0.4), ring(k + 1, 0.4), 1.6, COLOR_GLYPH, out_vertices, out_indices);
            }
            for y in [-0.42f32, 0.0, 0.42] {
                let half = (0.81 - y * y).max(0.0).sqrt() * r;
                push_line(center + Vec2::new(-half, y * r), center + Vec2::new(half, y * r), 1.6, COLOR_GLYPH, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleMoon => {
            // A crescent: outer arc and a shallower inner arc.
            const N: usize = 14;
            let outer = |k: usize| {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * k as f32 / N as f32;
                center + Vec2::new(-a.cos() * r * 0.95, a.sin() * r * 0.95)
            };
            let inner = |k: usize| {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * k as f32 / N as f32;
                center + Vec2::new(-a.cos() * r * 0.35, a.sin() * r * 0.95)
            };
            for k in 0..N {
                push_line(outer(k), outer(k + 1), 2.2, COLOR_GLYPH, out_vertices, out_indices);
                push_line(inner(k), inner(k + 1), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleTopo => {
            // Nested contour rings around a summit, off-center like a hill.
            for (k, s) in [1.0f32, 0.66, 0.34].iter().enumerate() {
                const N: usize = 18;
                let c = center + Vec2::new(r * 0.18 * k as f32, -r * 0.1 * k as f32);
                let pt = |j: usize| {
                    let a = j as f32 / N as f32 * std::f32::consts::TAU;
                    c + Vec2::new(a.cos() * r * 1.05 * s, a.sin() * r * 0.8 * s)
                };
                for j in 0..N {
                    push_line(pt(j), pt(j + 1), 1.8, COLOR_GLYPH, out_vertices, out_indices);
                }
            }
        }
        ToolbarAction::ToggleOptics => {
            // A lens with two rays meeting behind it.
            let lens_top = center + Vec2::new(0.0, -r * 1.0);
            let lens_bot = center + Vec2::new(0.0, r * 1.0);
            for s in [-1.0f32, 1.0] {
                let mut prev = lens_top;
                for k in 1..=8 {
                    let t = k as f32 / 8.0;
                    let y = lens_top.y + (lens_bot.y - lens_top.y) * t;
                    let x = center.x + s * r * 0.35 * (1.0 - (2.0 * t - 1.0).powi(2));
                    let p = Vec2::new(x, y);
                    push_line(prev, p, 1.8, COLOR_GLYPH, out_vertices, out_indices);
                    prev = p;
                }
            }
            let focus = center + Vec2::new(r * 1.05, 0.0);
            for dy in [-0.6f32, 0.6] {
                let hit = center + Vec2::new(0.0, r * dy);
                push_line(center + Vec2::new(-r * 1.1, r * dy), hit, 1.8, COLOR_GLYPH, out_vertices, out_indices);
                push_line(hit, focus, 1.8, COLOR_GLYPH, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleCircuit => {
            // A loop with a cell on the left and a bulb on the right.
            let (x0, x1, y0, y1) = (center.x - r * 1.0, center.x + r * 1.0, center.y - r * 0.8, center.y + r * 0.8);
            push_line(Vec2::new(x0, y0), Vec2::new(x1, y0), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(Vec2::new(x0, y1), Vec2::new(x1, y1), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(Vec2::new(x0, y0), Vec2::new(x0, center.y - r * 0.2), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(Vec2::new(x0, center.y + r * 0.2), Vec2::new(x0, y1), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(Vec2::new(x0 - r * 0.4, center.y - r * 0.2), Vec2::new(x0 + r * 0.4, center.y - r * 0.2), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(Vec2::new(x0 - r * 0.2, center.y + r * 0.2), Vec2::new(x0 + r * 0.2, center.y + r * 0.2), 3.5, COLOR_GLYPH, out_vertices, out_indices);
            let bulb = Vec2::new(x1, center.y);
            push_line(Vec2::new(x1, y0), Vec2::new(x1, y1), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_circle(bulb, r * 0.42, COLOR_GLYPH, 16, out_vertices, out_indices);
        }
        ToolbarAction::ToggleForce => {
            // A block on the floor pulled by an arrow.
            let ground = center.y + r * 0.75;
            push_line(Vec2::new(center.x - r * 1.1, ground), Vec2::new(center.x + r * 1.1, ground), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            let tl = Vec2::new(center.x - r * 1.0, ground - r * 0.95);
            let (w, h) = (r * 0.95, r * 0.95);
            let corners = [tl, tl + Vec2::new(w, 0.0), tl + Vec2::new(w, h), tl + Vec2::new(0.0, h)];
            for k in 0..4 {
                push_line(corners[k], corners[(k + 1) % 4], 2.0, COLOR_GLYPH, out_vertices, out_indices);
            }
            let (a, b) = (Vec2::new(tl.x + w, ground - h / 2.0), Vec2::new(center.x + r * 1.05, ground - h / 2.0));
            push_line(a, b, 2.5, COLOR_GLYPH, out_vertices, out_indices);
            push_line(b, b + Vec2::new(-r * 0.32, -r * 0.25), 2.5, COLOR_GLYPH, out_vertices, out_indices);
            push_line(b, b + Vec2::new(-r * 0.32, r * 0.25), 2.5, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::ToggleLab => {
            // An Erlenmeyer flask with liquid.
            let t = center.y - r;
            let b = center.y + r;
            let pts = [
                Vec2::new(center.x - r * 0.25, t),
                Vec2::new(center.x - r * 0.25, t + r * 0.7),
                Vec2::new(center.x - r * 0.95, b),
                Vec2::new(center.x + r * 0.95, b),
                Vec2::new(center.x + r * 0.25, t + r * 0.7),
                Vec2::new(center.x + r * 0.25, t),
            ];
            for w in pts.windows(2) {
                push_line(w[0], w[1], 2.0, COLOR_GLYPH, out_vertices, out_indices);
            }
            push_line(Vec2::new(center.x - r * 0.6, center.y + r * 0.35), Vec2::new(center.x + r * 0.6, center.y + r * 0.35), 2.0, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::ToggleGas => {
            // A cylinder with a piston and a few gas particles.
            let (l, rr) = (center.x - r * 0.7, center.x + r * 0.7);
            let (top, bot) = (center.y - r * 0.95, center.y + r * 0.95);
            push_line(Vec2::new(l, top), Vec2::new(l, bot), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(Vec2::new(l, bot), Vec2::new(rr, bot), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(Vec2::new(rr, bot), Vec2::new(rr, top), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            let py = center.y - r * 0.25;
            push_line(Vec2::new(l + 2.0, py), Vec2::new(rr - 2.0, py), 4.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(Vec2::new(center.x, py), Vec2::new(center.x, top - r * 0.2), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            for (dx, dy) in [(-0.35f32, 0.2f32), (0.3, 0.35), (-0.1, 0.65), (0.35, 0.75)] {
                push_circle(center + Vec2::new(dx * r, dy * r), r * 0.11, COLOR_GLYPH, 8, out_vertices, out_indices);
            }
        }
        ToolbarAction::ToggleReaction => {
            // "A + B → C": two dots, a plus, an arrow, a dot.
            let y = center.y;
            push_circle(Vec2::new(center.x - r * 1.05, y), r * 0.22, COLOR_GLYPH, 10, out_vertices, out_indices);
            push_line(Vec2::new(center.x - r * 0.72, y), Vec2::new(center.x - r * 0.38, y), 1.8, COLOR_GLYPH, out_vertices, out_indices);
            push_line(Vec2::new(center.x - r * 0.55, y - r * 0.17), Vec2::new(center.x - r * 0.55, y + r * 0.17), 1.8, COLOR_GLYPH, out_vertices, out_indices);
            push_circle(Vec2::new(center.x - r * 0.1, y), r * 0.22, COLOR_GLYPH, 10, out_vertices, out_indices);
            let (a, b) = (Vec2::new(center.x + r * 0.2, y), Vec2::new(center.x + r * 0.7, y));
            push_line(a, b, 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(b, b + Vec2::new(-r * 0.2, -r * 0.15), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(b, b + Vec2::new(-r * 0.2, r * 0.15), 2.0, COLOR_GLYPH, out_vertices, out_indices);
            push_circle(Vec2::new(center.x + r * 1.0, y), r * 0.22, COLOR_GLYPH, 10, out_vertices, out_indices);
        }
        ToolbarAction::ToggleMolecule => {
            // A bent molecule: a big ball with two small ones on sticks.
            let o = center + Vec2::new(0.0, -r * 0.25);
            for dx in [-1.0f32, 1.0] {
                let h = center + Vec2::new(dx * r * 0.85, r * 0.6);
                push_line(o, h, 2.5, COLOR_GLYPH, out_vertices, out_indices);
                push_circle(h, r * 0.28, COLOR_GLYPH, 12, out_vertices, out_indices);
            }
            push_circle(o, r * 0.45, COLOR_GLYPH, 16, out_vertices, out_indices);
        }
        ToolbarAction::ToggleAtom => {
            // Nucleus with two crossed elliptical orbits.
            push_circle(center, r * 0.22, COLOR_GLYPH, 12, out_vertices, out_indices);
            for rot in [0.5f32, -0.5] {
                let (s, c) = rot.sin_cos();
                const STEPS: usize = 24;
                for i in 0..STEPS {
                    let pt = |k: usize| {
                        let t = k as f32 / STEPS as f32 * std::f32::consts::TAU;
                        let p = Vec2::new(r * 1.05 * t.cos(), r * 0.42 * t.sin());
                        center + Vec2::new(p.x * c - p.y * s, p.x * s + p.y * c)
                    };
                    push_line(pt(i), pt(i + 1), 1.8, COLOR_GLYPH, out_vertices, out_indices);
                }
            }
        }
        ToolbarAction::CropToPage => {
            // A dashed frame on a page, an arrow out to a new page.
            let color = if state.crop_available { COLOR_GLYPH } else { COLOR_GLYPH_DISABLED };
            let tl = center + Vec2::new(-r * 1.05, -r * 0.95);
            let (w, h) = (r * 1.3, r * 1.1);
            let frame = [tl, tl + Vec2::new(w, 0.0), tl + Vec2::new(w, h), tl + Vec2::new(0.0, h), tl];
            for dash in crate::ink::dash_polyline(&frame, 4.0, 3.0) {
                push_line(dash[0], dash[dash.len() - 1], 2.0, color, out_vertices, out_indices);
            }
            let from = tl + Vec2::new(w * 0.6, h * 0.6);
            let to = center + Vec2::new(r * 0.95, r * 0.9);
            push_line(from, to, 2.5, color, out_vertices, out_indices);
            let d = (to - from).normalize() * r * 0.45;
            push_line(to, to - d + d.perp() * 0.7, 2.5, color, out_vertices, out_indices);
            push_line(to, to - d - d.perp() * 0.7, 2.5, color, out_vertices, out_indices);
        }
        ToolbarAction::ExportPdf => {
            // A little page outline with a downward export arrow.
            let w = r * 1.3;
            let h = r * 1.7;
            let top_left = center + Vec2::new(-w / 2.0, -h / 2.0 - r * 0.15);
            let t = 2.0;
            push_rect(top_left, Vec2::new(w, t), COLOR_GLYPH, out_vertices, out_indices);
            push_rect(top_left + Vec2::new(0.0, h - t), Vec2::new(w, t), COLOR_GLYPH, out_vertices, out_indices);
            push_rect(top_left, Vec2::new(t, h), COLOR_GLYPH, out_vertices, out_indices);
            push_rect(top_left + Vec2::new(w - t, 0.0), Vec2::new(t, h), COLOR_GLYPH, out_vertices, out_indices);
            let arrow_top = center + Vec2::new(0.0, -r * 0.15);
            let arrow_bottom = center + Vec2::new(0.0, r * 0.55);
            push_line(arrow_top, arrow_bottom, 2.5, COLOR_GLYPH, out_vertices, out_indices);
            push_line(arrow_bottom, arrow_bottom + Vec2::new(-r * 0.3, -r * 0.3), 2.5, COLOR_GLYPH, out_vertices, out_indices);
            push_line(arrow_bottom, arrow_bottom + Vec2::new(r * 0.3, -r * 0.3), 2.5, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::CycleBackground => {
            push_rect(center - Vec2::splat(r), Vec2::splat(r * 2.0), state.background.color(), out_vertices, out_indices);
            let border = [COLOR_GLYPH[0], COLOR_GLYPH[1], COLOR_GLYPH[2], 0.4];
            let t = 2.0;
            push_rect(center + Vec2::new(-r, -r), Vec2::new(r * 2.0, t), border, out_vertices, out_indices);
            push_rect(center + Vec2::new(-r, r - t), Vec2::new(r * 2.0, t), border, out_vertices, out_indices);

            let grid_line = [border[0], border[1], border[2], 0.6];
            match state.grid {
                GridPattern::Plain => {}
                GridPattern::Lined => {
                    push_line(center + Vec2::new(-r * 0.7, 0.0), center + Vec2::new(r * 0.7, 0.0), 1.5, grid_line, out_vertices, out_indices);
                }
                GridPattern::Checkered => {
                    push_line(center + Vec2::new(-r * 0.7, 0.0), center + Vec2::new(r * 0.7, 0.0), 1.5, grid_line, out_vertices, out_indices);
                    push_line(center + Vec2::new(0.0, -r * 0.7), center + Vec2::new(0.0, r * 0.7), 1.5, grid_line, out_vertices, out_indices);
                }
            }
        }
        ToolbarAction::PrevPage => {
            push_line(center + Vec2::new(r * 0.4, -r), center + Vec2::new(-r * 0.4, 0.0), 5.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center + Vec2::new(-r * 0.4, 0.0), center + Vec2::new(r * 0.4, r), 5.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center + Vec2::new(r * 0.55, -r), center + Vec2::new(r * 0.55, r), 3.0, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::NextPage => {
            push_line(center + Vec2::new(-r * 0.4, -r), center + Vec2::new(r * 0.4, 0.0), 5.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center + Vec2::new(r * 0.4, 0.0), center + Vec2::new(-r * 0.4, r), 5.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center + Vec2::new(-r * 0.55, -r), center + Vec2::new(-r * 0.55, r), 3.0, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::ToggleAbout => {
            // The usual "i" in a ring.
            for i in 0..24 {
                let at = |k: i32| Vec2::from_angle(k as f32 / 24.0 * std::f32::consts::TAU) * r;
                push_line(center + at(i), center + at(i + 1), 2.5, COLOR_GLYPH, out_vertices, out_indices);
            }
            push_circle(center + Vec2::new(0.0, -r * 0.45), 2.4, COLOR_GLYPH, 10, out_vertices, out_indices);
            push_line(center + Vec2::new(0.0, -r * 0.1), center + Vec2::new(0.0, r * 0.55), 3.5, COLOR_GLYPH, out_vertices, out_indices);
        }
        ToolbarAction::MinimizeToDesktop => {
            // Classic "minimize" glyph: a downward chevron over a
            // baseline, reading as "send this window down and away".
            push_line(center + Vec2::new(-r * 0.6, -r * 0.5), center + Vec2::new(0.0, r * 0.15), 4.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center + Vec2::new(r * 0.6, -r * 0.5), center + Vec2::new(0.0, r * 0.15), 4.0, COLOR_GLYPH, out_vertices, out_indices);
            push_rect(center + Vec2::new(-r * 0.75, r * 0.55), Vec2::new(r * 1.5, 3.0), COLOR_GLYPH, out_vertices, out_indices);
        }
    }
}

fn draw_brush_glyph(brush: BrushType, center: Vec2, r: f32, out_vertices: &mut Vec<Vertex>, out_indices: &mut Vec<u32>) {
    match brush {
        BrushType::Ballpoint => {
            push_line(center + Vec2::new(-r, r), center + Vec2::new(r, -r), 3.0, COLOR_GLYPH, out_vertices, out_indices);
        }
        BrushType::Calligraphy => {
            // A wedge: thick at one end, thin at the other, drawn as two
            // stacked lines of different width along the same diagonal.
            push_line(center + Vec2::new(-r, r), center, 7.0, COLOR_GLYPH, out_vertices, out_indices);
            push_line(center, center + Vec2::new(r, -r), 2.5, COLOR_GLYPH, out_vertices, out_indices);
        }
        BrushType::Highlighter => {
            let translucent = [COLOR_GLYPH[0], COLOR_GLYPH[1], COLOR_GLYPH[2], 0.55];
            push_rect(center - Vec2::new(r, r * 0.4), Vec2::new(r * 2.0, r * 0.8), translucent, out_vertices, out_indices);
        }
        BrushType::LaserPointer => {
            push_circle(center, 4.0, COLOR_GLYPH, 12, out_vertices, out_indices);
            for i in 0..6 {
                let theta = i as f32 / 6.0 * std::f32::consts::TAU;
                let dir = Vec2::new(theta.cos(), theta.sin());
                push_line(center + dir * (r * 0.55), center + dir * r, 2.0, COLOR_GLYPH, out_vertices, out_indices);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_dots_jump_and_delete_keeps_flyout_open() {
        let mut bar = Toolbar::layout(Vec2::new(1920.0, 1080.0));
        bar.set_page_count(1);
        let dots = bar.page_dot_centers(3);
        assert!(dots.is_empty() || bar.page_dot_at(dots[0]).is_none(), "one page: no dots to tap");
        bar.set_page_count(3);
        let dots = bar.page_dot_centers(3);
        assert_eq!(dots.len(), 3);
        // A finger a little off the dot still hits it, and the band counts
        // as toolbar (no stray stroke).
        let near = dots[2] + Vec2::new(10.0, 12.0);
        assert!(bar.contains(near));
        assert_eq!(bar.hit_test(near), Some(ToolbarAction::GoToPage(2)));
        assert!(!bar.contains(dots[0] - Vec2::new(0.0, 40.0)));

        // Open the page group, tap "Bu sayfayı sil": flyout stays for the
        // confirming tap.
        let gi = ENTRIES.iter().position(|e| matches!(e, Entry::Group(a) if a.contains(&ToolbarAction::DeletePage))).unwrap();
        let (pos, size) = bar.button_rects[gi];
        assert_eq!(bar.hit_test(pos + size / 2.0), None);
        let Entry::Group(actions) = &ENTRIES[gi] else { unreachable!() };
        let k = actions.iter().position(|a| *a == ToolbarAction::DeletePage).unwrap();
        let (cpos, csize) = bar.flyout_child_rects(gi)[k];
        assert_eq!(bar.hit_test(cpos + csize / 2.0), Some(ToolbarAction::DeletePage));
        assert!(bar.has_open_group());
    }

    #[test]
    fn flyouts_stay_on_a_narrow_screen() {
        let screen = Vec2::new(1280.0, 800.0);
        let bar = Toolbar::layout(screen);
        for gi in 0..ENTRIES.len() {
            for (pos, size) in bar.flyout_child_rects(gi) {
                assert!(pos.x >= 0.0 && pos.x + size.x <= screen.x, "group {gi}");
            }
        }
    }
}
