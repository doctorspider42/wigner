//! Klej między egui a `wigner-cloud`: renderer siedzi w `callback_resources`
//! egui-wgpu, a każda klatka wrzuca do kolejki callback z parametrami.

use eframe::egui;
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor};
use crate::{wgpu, CloudFrame, CloudRenderer, CloudSettings, RenderStats};

/// Renderery chmur: slot 0 = główna, kolejne = podglądy (każdy ma własne cząstki i bufory).
#[derive(Default)]
struct Slots(Vec<Option<CloudRenderer>>);

/// Rejestruje renderer chmury w zasobach egui-wgpu. Wołane raz, przy starcie.
pub fn install(rs: &egui_wgpu::RenderState, settings: &CloudSettings) {
    install_slot(rs, 0, settings);
}

/// Dodatkowa, niezależna chmura (np. podgląd w oknie preferencji).
pub fn install_slot(rs: &egui_wgpu::RenderState, slot: usize, settings: &CloudSettings) {
    let renderer = CloudRenderer::new(&rs.device, rs.target_format, 1, settings);
    let mut w = rs.renderer.write();
    if w.callback_resources.get::<Slots>().is_none() {
        w.callback_resources.insert(Slots::default());
    }
    let slots = &mut w.callback_resources.get_mut::<Slots>().unwrap().0;
    if slots.len() <= slot {
        slots.resize_with(slot + 1, || None);
    }
    slots[slot] = Some(renderer);
}

pub fn has_slot(rs: &egui_wgpu::RenderState, slot: usize) -> bool {
    rs.renderer.read().callback_resources.get::<Slots>().is_some_and(|s| s.0.get(slot).is_some_and(|r| r.is_some()))
}

pub fn stats(rs: &egui_wgpu::RenderState) -> Option<RenderStats> {
    rs.renderer.read().callback_resources.get::<Slots>().and_then(|s| s.0.first()?.as_ref().map(|r| r.stats().clone()))
}

struct CloudCallback {
    frame: CloudFrame,
    settings: CloudSettings,
    size_px: [u32; 2],
    slot: usize,
}

impl CallbackTrait for CloudCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(r) = resources.get_mut::<Slots>().and_then(|s| s.0.get_mut(self.slot)?.as_mut()) {
            r.prepare(device, queue, encoder, self.size_px, &self.frame, &self.settings);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        if let Some(r) = resources.get::<Slots>().and_then(|s| s.0.get(self.slot)?.as_ref()) {
            r.paint(render_pass);
        }
    }
}

/// Rysuje chmurę w prostokącie `rect`.
pub fn paint(ui: &egui::Ui, rect: egui::Rect, frame: CloudFrame, settings: &CloudSettings) {
    paint_slot(ui, rect, frame, settings, 0);
}

/// Rysuje chmurę z danego slotu (patrz [`install_slot`]).
pub fn paint_slot(ui: &egui::Ui, rect: egui::Rect, frame: CloudFrame, settings: &CloudSettings, slot: usize) {
    let ppp = ui.ctx().pixels_per_point();
    let size_px = [
        (rect.width() * ppp).round().max(1.0) as u32,
        (rect.height() * ppp).round().max(1.0) as u32,
    ];
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(
        rect,
        CloudCallback { frame, settings: settings.clone(), size_px, slot },
    ));
}
