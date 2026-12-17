use calcite_plugins::Plugins;
use calcite_plugins::bossbars::{Bar, BossBars as PluginBars, Handle, Update};

use super::{BossBar, BossBars, COLORS, OVERLAYS, Outbox, Viewer};
use crate::game::Game;
use crate::game::plugins::{message, rich};

impl BossBars {
    pub(in crate::game) fn collect(&mut self, plugins: &Plugins) -> Outbox {
        let mut out = Outbox::new();
        self.temporary.retain(|&index, (owner, bar)| {
            let alive = plugins.bar_alive(index, *owner, bar.event.event().uuid());
            if !alive {
                bar.event.remove_all_players(&mut out);
            }
            alive
        });
        out
    }
}

impl BossBar {
    fn set_progress(&mut self, progress: f32, out: &mut Outbox) {
        self.value = (progress * self.max as f32).round() as i32;
        self.dirty |= self.event.event().progress() != progress;
        self.event.set_progress(progress, out);
    }

    fn set_flags(&mut self, flags: u8, out: &mut Outbox) {
        self.dirty |= self.event.event().properties() != flags;
        self.event.set_properties(flags, out);
    }
}

impl PluginBars for Game {
    fn bar_ids(&self) -> Vec<String> {
        self.boss_bars.ids().map(str::to_owned).collect()
    }

    fn read_bar(&self, handle: Handle<'_>) -> Option<Bar> {
        let bar = match handle {
            Handle::Keyed(key) => self.boss_bars.get(key)?,
            Handle::Transient(index) => &self.boss_bars.temporary.get(&index)?.1,
        };
        let event = bar.event.event();
        Some(Bar {
            uuid: event.uuid(),
            name: message(bar.name()),
            progress: event.progress(),
            color: bar.color(),
            overlay: bar.overlay(),
            flags: event.properties(),
            visible: bar.visible(),
            viewers: bar.viewers().iter().map(|viewer| viewer.uuid).collect(),
        })
    }

    fn create_bar(&mut self, handle: Handle<'_>, owner: usize, bar: Bar) -> bool {
        if bar.color >= COLORS.len() || bar.overlay >= OVERLAYS.len() || bar.flags > 7
            || !(0.0..=1.0).contains(&bar.progress) || !bar.viewers.is_empty() {
            return false;
        }
        let Some(name) = rich(&bar.name) else { return false; };
        let bars=&mut self.boss_bars;
        let target=match handle {
            Handle::Keyed(key)=>{
                if bars.get(key).is_some(){return false;}
                bars.create(key,name,bar.uuid);
                bars.bars.get_mut(key).unwrap()
            }
            Handle::Transient(index)=>{
                let entry=bars.temporary.entry(index);
                let std::collections::hash_map::Entry::Vacant(empty)=entry else{return false;};
                &mut empty.insert((owner,BossBar::new("",name,bar.uuid))).1
            }
        };
        let mut out=Outbox::new();
        target.set_progress(bar.progress,&mut out);
        target.set_color(bar.color,&mut out);
        target.set_overlay(bar.overlay,&mut out);
        target.set_flags(bar.flags,&mut out);
        target.set_visible(bar.visible,&mut out);
        true
    }

    fn update_bar(&mut self, handle: Handle<'_>, update: Update) -> bool {
        let player=match update{
            Update::Add(uuid)|Update::Remove(uuid)=>self.player_by_uuid(uuid).map(|connection|Viewer{connection,uuid}),
            _=>None,
        };
        let Some(bar)=(match handle{
            Handle::Keyed(key)=>self.boss_bars.bars.get_mut(key),
            Handle::Transient(index)=>self.boss_bars.temporary.get_mut(&index).map(|(_,bar)|bar),
        }) else{return false;};
        let mut out=Outbox::new();
        match update{
            Update::Add(_) | Update::Remove(_)=>{
                let Some(viewer)=player else{return false;};
                match (handle,update) {
                    (Handle::Keyed(_),Update::Add(_))=>bar.add_player(viewer,&mut out),
                    (Handle::Keyed(_),_)=>bar.remove_player(viewer,&mut out),
                    (_,Update::Add(_))=>bar.event.add_player(viewer,&mut out),
                    _=>bar.event.remove_player(viewer,&mut out),
                }
            }
            Update::Clear=>bar.remove_all_players(&mut out),
            Update::Name(name)=>{
                let Some(name)=rich(&name) else{return false;};
                bar.set_name(name,&mut out);
            }
            Update::Progress(progress) if (0.0..=1.0).contains(&progress)=>bar.set_progress(progress,&mut out),
            Update::Color(color) if color<COLORS.len()=>bar.set_color(color,&mut out),
            Update::Overlay(overlay) if overlay<OVERLAYS.len()=>bar.set_overlay(overlay,&mut out),
            Update::Flags(flags) if flags<=7=>bar.set_flags(flags,&mut out),
            Update::Visible(visible)=>bar.set_visible(visible,&mut out),
            _=>return false,
        }
        self.deliver_boss_bar_packets(out);
        true
    }

    fn remove_bar(&mut self, key: &str) -> bool {
        if self.boss_bars.get(key).is_none(){return false;}
        let mut out=Outbox::new();
        self.boss_bars.remove(key,&mut out);
        self.deliver_boss_bar_packets(out);
        true
    }
}
