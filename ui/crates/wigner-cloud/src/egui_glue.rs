//! Klej między egui a `wigner-cloud`: renderer siedzi w `callback_resources`
//! egui-wgpu, a każda klatka wrzuca do kolejki callback z parametrami.

use eframe::egui;
use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor};
use crate::{wgpu, CloudFrame, CloudRenderer, CloudSettings, RenderStats};

/// Rejestruje renderer chmury w zasobach egui-wgpu. Wołane raz, przy starcie.
pub fn install(rs: &egui_wgpu::RenderState, settings: &CloudSettings) {
    let renderer = CloudRenderer::new(&rs.device, rs.target_format, 1, settings);
    rs.renderer.write().callback_resources.insert(renderer);
}

pub fn stats(rs: &egui_wgpu::RenderState) -> Option<RenderStats> {
    rs.renderer.read().callback_resources.get::<CloudRenderer>().map(|r| r.stats().clone())
}

struct CloudCallback {
    frame: CloudFrame,
    settings: CloudSettings,
    size_px: [u32; 2],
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
        if let Some(r) = resources.get_mut::<CloudRenderer>() {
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
        if let Some(r) = resources.get::<CloudRenderer>() {
            r.paint(render_pass);
        }
    }
}

/// Rysuje chmurę w prostokącie `rect`.
pub fn paint(ui: &egui::Ui, rect: egui::Rect, frame: CloudFrame, settings: &CloudSettings) {
    let ppp = ui.ctx().pixels_per_point();
    let size_px = [
        (rect.width() * ppp).round().max(1.0) as u32,
        (rect.height() * ppp).round().max(1.0) as u32,
    ];
    ui.painter().add(egui_wgpu::Callback::new_paint_callback(
        rect,
        CloudCallback { frame, settings: settings.clone(), size_px },
    ));
}
