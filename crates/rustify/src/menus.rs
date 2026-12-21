use super::*;
use actions::{PlaylistPosition as Position, RootlistPosition as Root};
use changes::Change;
use rust_glass::geometry::smoothstep;

pub struct MenuExit {
    at: f64,
    confirmed: bool,
}

pub enum Menu {
    Create,
    Edit {
        uri: String,
        name: String,
        desc: String,
        folder: bool,
    },
    Delete(String, String),
    Logout,
    Clear,
    Song(Box<Track>, Option<(String, String)>),
    Pick(Box<Track>),
    Library(LibraryItem),
    Details(String, String, bool),
    Move(String),
}
impl Menu {
    pub fn track(t: Track, src: Option<(String, String)>) -> Self {
        Self::Song(Box::new(t), src)
    }
}
enum Do {
    Open(Route),
    Play(Route),
    Change(Change),
    Copy(String),
    Next(Menu),
    PlayTrack,
    Queue(bool),
    Edit(String),
    Pin(String, bool),
}
use Menu::*;
fn copy(ctx: &mut Context, uri: &str) {
    let link = uri.strip_prefix("spotify:").map_or_else(
        || uri.to_owned(),
        |s| format!("https://open.spotify.com/{}", s.replace(':', "/")),
    );
    ctx.copy_text(link);
    ctx.toast(Some(Icon::Copy), "Link copied")
}
impl Desk {
    pub fn popup(&mut self, ctx: &mut Context, menu: Menu) {
        if matches!(&menu, Menu::Song(t, _) if t.narration.is_some()) {
            self.open_dj();
            return;
        }
        self.v.menu = Some(menu);
        self.v.menu_exit = None;
        self.v.menu_time = ctx.time;
        self.v.menu_pos = ctx.pointer_or(ctx.screen.center());
        ctx.set_focus(None);
        ctx.request_repaint()
    }
    fn options(&self, m: &Menu) -> Vec<(Icon, String, Do)> {
        let mut list = Vec::new();
        let mut add = |i, s: &str, d| list.push((i, s.to_owned(), d));
        match m {
            Create => {
                for folder in [false, true] {
                    add(
                        if folder { Icon::Folder } else { Icon::Music },
                        if folder { "New folder" } else { "New playlist" },
                        Do::Next(Edit {
                            uri: String::new(),
                            name: String::new(),
                            desc: String::new(),
                            folder,
                        }),
                    )
                }
            }
            Song(t, src) => {
                add(Icon::Play, "Play", Do::PlayTrack);
                add(Icon::Forward, "Play next", Do::Queue(true));
                add(Icon::Queue, "Add to queue", Do::Queue(false));
                if !local_files::is_local_uri(&t.uri) {
                    let saved = self.saved(&t.uri);
                    if t.uri.starts_with("spotify:track:") {
                        add(
                            Icon::Heart,
                            if saved {
                                "Remove from Liked Songs"
                            } else {
                                "Add to Liked Songs"
                            },
                            Do::Change(Change::Like((**t).clone(), !saved)),
                        )
                    }
                    add(Icon::Plus, "Add to playlist", Do::Next(Pick(t.clone())));
                    if let Some(al) = &t.album {
                        if !al.uri.is_empty() {
                            add(Icon::Music, "Go to album", Do::Open(Route::item(&al.uri)))
                        }
                    }
                    for ar in &t.artists {
                        if !ar.uri.is_empty() {
                            add(
                                Icon::User,
                                &format!("Go to {}", ar.name),
                                Do::Open(Route::item(&ar.uri)),
                            )
                        }
                    }
                    if let Some((u, id)) = src {
                        if let Some(Page::List(p)) =
                            self.pages.get(&Route::item(u)).map(AsRef::as_ref)
                        {
                            if let Some(i) = p.uids.iter().position(|v| v == id) {
                                let mv = |pos| Do::Change(Change::Move(u.clone(), id.clone(), pos));
                                if i > 0 {
                                    add(
                                        Icon::ChevronUp,
                                        "Move up",
                                        mv(Position::BeforeUid(p.uids[i - 1].clone())),
                                    );
                                    add(Icon::ArrowUp, "Move to top", mv(Position::Top))
                                }
                                if i + 1 < p.uids.len() {
                                    add(
                                        Icon::ChevronDown,
                                        "Move down",
                                        mv(Position::AfterUid(p.uids[i + 1].clone())),
                                    );
                                    add(Icon::Download, "Move to bottom", mv(Position::Bottom))
                                }
                                add(
                                    Icon::Trash,
                                    "Remove from playlist",
                                    Do::Change(Change::Remove(u.clone(), id.clone())),
                                )
                            }
                        }
                    }
                    add(Icon::Link, "Copy link", Do::Copy(t.uri.clone()))
                }
            }
            Pick(t) => {
                let mut seen = HashSet::new();
                let mut choices = Vec::new();
                for p in self.pages.values() {
                    if let Page::Library(l) = p.as_ref() {
                        for i in l
                            .items
                            .iter()
                            .filter(|i| i.kind == LibraryKind::Playlist && i.subtitle == "You")
                        {
                            if seen.insert(i.uri.clone()) {
                                choices.push(i)
                            }
                        }
                    }
                }
                choices.sort_by_key(|i| (&i.name, &i.uri));
                for i in choices {
                    add(
                        Icon::Music,
                        &i.name,
                        Do::Change(Change::Add(i.uri.clone(), (**t).clone())),
                    )
                }
            }
            Move(u) => {
                add(
                    Icon::ArrowUp,
                    "Top of library",
                    Do::Change(Change::Place(u.clone(), Root::Top)),
                );
                add(
                    Icon::Download,
                    "Bottom of library",
                    Do::Change(Change::Place(u.clone(), Root::Bottom)),
                );
                for f in self
                    .library()
                    .iter()
                    .filter(|i| i.kind == LibraryKind::Folder)
                {
                    if let Some((_, hash)) = f.uri.rsplit_once(":folder:") {
                        add(
                            Icon::Folder,
                            &f.name,
                            Do::Change(Change::Place(
                                u.clone(),
                                Root::BeforeUri(format!("spotify:end-group:{hash}")),
                            )),
                        )
                    }
                }
            }
            Library(item) if item.kind == LibraryKind::Folder => {
                add(
                    Icon::Folder,
                    "Open folder",
                    Do::Open(Route::Library(item.uri.clone())),
                );
                add(
                    Icon::Pencil,
                    "Rename",
                    Do::Next(Edit {
                        uri: item.uri.clone(),
                        name: item.name.clone(),
                        desc: String::new(),
                        folder: true,
                    }),
                );
                add(
                    Icon::Trash,
                    "Delete folder",
                    Do::Next(Delete(item.uri.clone(), item.name.clone())),
                )
            }
            Library(_) | Details(..) => {
                let (u, name, own, item) = match m {
                    Library(i) => (
                        &i.uri,
                        &i.name,
                        i.kind == LibraryKind::Playlist && i.subtitle == "You",
                        Some(i),
                    ),
                    Details(u, n, b) => (u, n, *b, self.library().iter().find(|i| i.uri == *u)),
                    _ => unreachable!(),
                };
                let u = match item.map(|i| i.kind) {
                    Some(LibraryKind::LikedSongs) => LIKED.into(),
                    Some(LibraryKind::YourEpisodes) => {
                        format!("spotify:playlist:{YOUR_EPISODES_PLAYLIST_ID}")
                    }
                    _ => u.clone(),
                };
                add(Icon::Play, "Play", Do::Play(Route::item(&u)));
                add(Icon::ChevronRight, "Open", Do::Open(Route::item(&u)));
                if let Some(i) = item {
                    add(
                        Icon::Pin,
                        if i.pinned { "Unpin" } else { "Pin to library" },
                        Do::Pin(i.uri.clone(), !i.pinned),
                    );
                    if i.kind == LibraryKind::Playlist {
                        add(Icon::Folder, "Move to…", Do::Next(Move(u.clone())))
                    }
                    if !own
                        && !matches!(i.kind, LibraryKind::LikedSongs | LibraryKind::YourEpisodes)
                    {
                        add(
                            Icon::Minus,
                            "Remove from library",
                            Do::Change(Change::Save(i.clone(), false)),
                        )
                    }
                }
                if own {
                    add(Icon::Pencil, "Edit details", Do::Edit(u.clone()));
                    add(
                        Icon::Eye,
                        "Make public",
                        Do::Change(Change::Public(u.clone(), true)),
                    );
                    add(
                        Icon::User,
                        "Make private",
                        Do::Change(Change::Public(u.clone(), false)),
                    );
                    add(
                        Icon::Trash,
                        "Delete playlist",
                        Do::Next(Delete(u.clone(), name.clone())),
                    )
                }
                add(Icon::Link, "Copy link", Do::Copy(u))
            }
            _ => (),
        }
        list
    }
    fn dismiss_menu(&mut self, ctx: &mut Context, menu: Menu, confirmed: bool) {
        ctx.set_focus(None);
        ctx.request_repaint();
        if ctx.theme.reduce_motion {
            self.v.logout = confirmed && matches!(menu, Logout);
        } else {
            self.v.menu_exit = Some(MenuExit {
                at: ctx.time,
                confirmed,
            });
            self.v.menu = Some(menu);
        }
    }

    pub fn menu(&mut self, ctx: &mut Context) {
        let Some(mut m) = self.v.menu.take() else {
            return;
        };
        let closing = self.v.menu_exit.is_some();
        let entered = |now: f64| ((now - self.v.menu_time) / 0.18).clamp(0., 1.) as f32;
        let appear = |t: f32| 1. - (1. - t).powi(3);
        let (t, presence) = if let Some(exit) = &self.v.menu_exit {
            let progress = ((ctx.time - exit.at) / 0.15) as f32;
            if progress >= 1. || ctx.theme.reduce_motion {
                self.v.logout = exit.confirmed && matches!(m, Logout);
                self.v.menu_exit = None;
                ctx.set_focus(None);
                ctx.request_repaint();
                return;
            }
            let from = entered(exit.at);
            let fade = 1. - smoothstep(0., 1., progress);
            (from * (1. - progress), appear(from) * fade)
        } else if ctx.theme.reduce_motion {
            (1., 1.)
        } else {
            let t = entered(ctx.time);
            (t, appear(t))
        };
        if t < 1. || closing {
            ctx.request_repaint();
        }
        let escape = ctx.input.take_key(Key::Escape);
        if matches!(m, Logout) {
            match sign_out_dialog(ctx, self.v.menu_time, t, presence, closing, escape) {
                Some(confirmed) if !closing => self.dismiss_menu(ctx, m, confirmed),
                _ => self.v.menu = Some(m),
            }
            return;
        }
        let dialog = matches!(m, Edit { .. } | Delete(..) | Clear);
        let options = self.options(&m);
        let w = if dialog { 428. } else { 278. };
        let pad = if dialog { 22. } else { 10. };
        let h = match &m {
            Edit { uri, folder, .. } if !uri.is_empty() && !*folder => 300.,
            Edit { .. } => 200.,
            Delete(..) | Clear => 206.,
            _ => (options.len() as f32 * 38. + 24.).clamp(74., ctx.screen.height() - 40.),
        };
        let area = if dialog {
            Rect::from_center_size(ctx.screen.center(), vec2(w, h))
        } else {
            Rect::from_min_size(self.v.menu_pos, vec2(w, h)).clamp_inside(ctx.screen.shrink(12.))
        };
        let block = ctx.layer(Id::new("scrim"), Order::Modal);
        ctx.interact(
            Id::new("block"),
            ctx.screen,
            ctx.screen,
            block,
            Sense::Click,
        );
        let s = ctx.screen;
        ctx.painter(block, s).fill(
            s,
            0.,
            Color::black(if dialog { 0.52 * t } else { 0.14 * t }),
        );
        let mut close = escape || ctx.pressed_outside(area);
        let mut selected = None;
        let offset = 1. - presence;
        Panel::new(("options",self.v.menu_time.to_bits()),area.scale_from_center(1.-0.08*offset,1.-0.12*offset))
            .presence(1.-offset)
            .order(Order::Popup)
            .padding(pad)
            .corner(if dialog { 24. } else { 22. })
            .show(ctx,|ui|{
 if closing || close { freeze_menu(ui); }
 let a=ui.available();
 match &mut m{
 Edit{uri,name,desc,folder}=>{
 let create=uri.is_empty();
 heading(ui,match(create,*folder){(true,true)=>"Create folder",(true,false)=>"Create playlist",(false,true)=>"Rename folder",_=>"Edit playlist"});
 let r=ui.add(TextEdit::new(name).width(a.width()).hint("Name"));
 if ui.ctx.time==self.v.menu_time{ui.ctx.set_focus(Some(r.id))}
 if !*folder&&!create{ui.add(TextEdit::new(desc).width(a.width()).rows(3).hint("Description"));}
 let valid=!name.trim().is_empty();
 if buttons(ui,a,if create{"Create"}else{"Save"},&mut close)&&valid{
 selected=Some(Do::Change(if create{Change::Create(name.trim().into(),*folder)}else{Change::Edit(uri.clone(),name.trim().into(),desc.trim().into())}))
 }
 }
 Delete(..)|Clear=>{
 let (label,body,ok)=match &m{
 Delete(u,n)=>("Remove from library?",if u.contains(":folder:"){format!("Delete “{n}” and all playlists inside this folder?")}else{format!("Remove “{n}” from your library?")},"Delete"),
 _=>("Clear audio cache?","Downloaded audio will be fetched again as needed. Local files are kept.".into(),"Clear")};
 heading(ui,label);para(ui,&ellipsize(&body,120));
 if buttons(ui,a,ok,&mut close){
 match &m{Delete(u,_)=>selected=Some(Do::Change(Change::Delete(u.clone()))),_=>self.jobs.cache(true)}
 close=true
 }
 }
 _=>{
 if options.is_empty(){para(ui,"No editable playlists. Create one in Your Library.")}
 ScrollArea::new().show(ui,|ui|{
 ui.spacing=0.;
 for(n,(i,label,d))in options.into_iter().enumerate(){
 let b=row(ui,38.);
 if !ui.clip.intersects(&b){continue}
 let(r,h)=hit(ui,n,b,&label);
 let down=press(ui,&r);
 let item=b.shrink(down*1.5);
 let danger=i==Icon::Trash;
 let icon_color=if danger||i==Icon::Heart{PINK}else{MUTED.lerp(WHITE,h)};
 let mut p=ui.painter();
 p.fill(item,12.,Color::white(0.105*h));
 p.stroke(item,12.,1.,Color::white(0.075*h));
 p.icon(vec2(item.left()+20.,item.center().y),18.,i,icon_color);
 text(ui,sub(item,42.,0.,item.width()-52.,38.),&label,14.5,Weight::Medium,if danger{PINK}else{WHITE});
 if r.clicked(){selected=Some(d)}
 }
 });
 }
 }
 });
        if closing {
            self.v.menu = Some(m);
        } else if let Some(d) = selected {
            ctx.set_focus(None);
            match d {
                Do::Change(c) => self.change(ctx, c),
                Do::Open(r) => self.go(r),
                Do::Copy(u) => copy(ctx, &u),
                Do::Play(r) => self.play_route(ctx, r),
                Do::Pin(u, on) => self.change(ctx, Change::Pin(u, on)),
                Do::Next(menu) => self.popup(ctx, menu),
                Do::Edit(u) => {
                    if let Some(Page::List(p)) = self.pages.get(&Route::item(&u)).map(AsRef::as_ref)
                    {
                        self.popup(
                            ctx,
                            Edit {
                                uri: u,
                                name: p.title.clone(),
                                desc: p.description.clone(),
                                folder: false,
                            },
                        )
                    } else {
                        self.go(Route::item(&u));
                        self.v.edit_when_ready = Some(u)
                    }
                }
                Do::PlayTrack => {
                    if let Song(t, _) = m {
                        self.single(&t)
                    }
                }
                Do::Queue(next) => {
                    if let Song(t, _) = m {
                        if next {
                            self.player.play_next(*t)
                        } else {
                            self.player.add_to_queue(*t)
                        }
                        ctx.toast(
                            Some(Icon::Queue),
                            if next {
                                "Playing next"
                            } else {
                                "Added to queue"
                            },
                        )
                    }
                }
            }
        } else if close {
            self.dismiss_menu(ctx, m, false);
        } else {
            self.v.menu = Some(m)
        }
    }
}
fn freeze_menu(ui: &mut Ui) {
    ui.enabled = false;
    // Cancel rust-glass's disabled tint; the panel already fades its contents.
    ui.opacity /= 0.4;
}

fn sign_out_dialog(
    ctx: &mut Context,
    opened: f64,
    t: f32,
    presence: f32,
    closing: bool,
    escape: bool,
) -> Option<bool> {
    let screen = ctx.screen;
    let area = Rect::from_center_size(screen.center(), vec2(506., 200.));
    let layer = ctx.layer(Id::new("sign-out-scrim"), Order::Modal);
    ctx.interact(Id::new("sign-out-block"), screen, screen, layer, Sense::Click);
    let dismiss = escape || ctx.pressed_outside(area);
    if !ctx.theme.reduce_motion && ctx.quality != Quality::Low && t > 0.01 {
        ctx.painter(layer, screen).blur(screen, 0., 8. * t);
    }
    ctx.painter(layer, screen)
        .fill(screen, 0., Color::black(0.42 * t));
    let offset = 1. - presence;
    let panel = area.scale_from_center(1. - 0.08 * offset, 1. - 0.12 * offset);
    Panel::new("sign-out", panel)
        .order(Order::Popup)
        .presence(presence)
        .corner(36.)
        .padding(28.)
        .show(ctx, |ui| {
            if closing || dismiss {
                freeze_menu(ui);
            }
            let a = ui.available();
            center(
                ui,
                sub(a, 0., 0., a.width(), 38.),
                "Sign out of Rustify?",
                30.,
                Weight::Bold,
                WHITE,
            );
            center(
                ui,
                sub(a, 0., 39., a.width(), 24.),
                "Playback will stop and you’ll be signed out on this device.",
                14.,
                Weight::Medium,
                MUTED,
            );
            let w = (a.width() - 12.) * 0.5;
            let cancel = rect(a.left(), a.bottom() - 54., w, 54.);
            let confirm = cancel.translate(vec2(w + 12., 0.));
            let rings = ui.ctx.theme.focus_ring;
            ui.ctx.theme.focus_ring = true;
            if ui.enabled && ui.ctx.time > opened && !ui.ctx.shows_focus(ui.make_id("sign-out")) {
                ui.ctx.set_focus(Some(ui.make_id("update-secondary")));
            }
            let cancelled = updater::update_secondary(ui, cancel, "Cancel");
            let (r, hover) = hit(ui, "sign-out", confirm, "Sign out");
            let body = confirm.shrink(press(ui, &r) * 1.5);
            let red = Color::hex(0xff485c);
            {
                let mut p = ui.painter();
                p.shadow(body, Corner::Capsule, 15., red.fade(0.2 + 0.12 * hover));
                p.gradient(
                    body,
                    Corner::Capsule,
                    Color::hex(0xf74458).lerp(Color::hex(0xff5869), hover),
                    Color::hex(0xcc1d3d).lerp(Color::hex(0xe82948), hover),
                    vec2(0.12, 1.),
                );
                p.stroke(body, Corner::Capsule, 1., Color::white(0.22));
            }
            center(ui, body, "Sign out", 17., Weight::Bold, Color::WHITE);
            ui.ctx.theme.focus_ring = rings;
            if dismiss || cancelled {
                Some(false)
            } else if r.clicked() {
                Some(true)
            } else {
                None
            }
        })
}

fn buttons(ui: &mut Ui, a: Rect, ok: &str, close: &mut bool) -> bool {
    let b = rect(a.right() - 114., a.bottom() - 39., 114., 39.);
    if pill(
        ui,
        "cancel",
        b.translate(vec2(-126., 0.)),
        "Cancel",
        None,
        false,
    ) {
        *close = true
    }
    pill(ui, "confirm", b, ok, None, true)
}
