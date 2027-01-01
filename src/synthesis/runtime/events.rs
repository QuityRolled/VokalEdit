use super::worker::Event;
use eframe::egui;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}, mpsc::{SendError, Sender}};

#[derive(Clone)]
pub(super) struct RenderWake {
    repaint: egui::Context,
    pending: Arc<AtomicBool>,
}

impl RenderWake {
    pub fn new(repaint: egui::Context) -> Self {
        Self { repaint, pending: Arc::new(AtomicBool::new(false)) }
    }

    pub fn begin_poll(&self) { self.pending.store(false, Ordering::Release); }

    pub fn request(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            // Wake the UI immediately; the next poll clears `pending`, so a
            // burst of worker progress events still costs one frame each.
            self.repaint.request_repaint();
        }
    }
}

#[derive(Clone)]
pub(super) struct Events {
    sender: Sender<Event>,
    wake: RenderWake,
    pub diagnostics: super::worker::diagnostics::Diagnostics,
}

impl Events {
    pub fn new(sender: Sender<Event>, wake: RenderWake, diagnostics: super::worker::diagnostics::Diagnostics) -> Self {
        Self { sender, wake, diagnostics }
    }

    pub fn send(&self, event: Event) -> Result<(), SendError<Event>> {
        if let Event::Progress { owner, stage, .. } = &event
            && !self.diagnostics.progress(*owner, stage)
        {
            return Ok(());
        }
        let urgent = matches!(&event, Event::Voice { .. } | Event::Ready | Event::Error { .. } | Event::Warning { .. });
        self.sender.send(event)?;
        if urgent { self.wake.repaint.request_repaint_of(egui::ViewportId::ROOT); }
        else { self.wake.request(); }
        Ok(())
    }
}

pub(super) struct WakeOnExit(pub egui::Context);

impl Drop for WakeOnExit {
    fn drop(&mut self) {
        self.0.request_repaint();
    }
}
