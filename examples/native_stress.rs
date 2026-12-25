#[cfg(not(windows))]
fn main() { println!("INCONCLUSIVE native-stress Windows only"); std::process::exit(2); }
#[cfg(windows)]
fn main() { native::main(); }
#[cfg(windows)]
mod native {
use rust_glass::prelude::*;
use rust_glass::{context::HostCommand, winit::{dpi::PhysicalSize, raw_window_handle::{HasWindowHandle, RawWindowHandle}, window::Window as NativeWindow}};
use std::{sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}}, time::{Duration, Instant}};
const MIN: (f32,f32)=(320.,240.);
const ZOOM:f32=1.35;
#[repr(C)] struct WinRect { left:i32,top:i32,right:i32,bottom:i32 }
#[link(name="user32")]
unsafe extern "system" {
    fn GetClientRect(hwnd:isize, r:*mut WinRect)->i32;
    fn IsWindowVisible(hwnd:isize)->i32;
    fn IsIconic(hwnd:isize)->i32;
    fn GetDpiForWindow(hwnd:isize)->u32;
}
#[derive(Clone,Copy)] struct Native { size:(u32,u32), dpi:u32, visible:bool, mini:bool, hwnd:isize }
fn native_window(w:&NativeWindow)->Option<Native> {
    let RawWindowHandle::Win32(h)=w.window_handle().ok()?.as_raw() else{return None;};
    let hwnd=h.hwnd.get();
    let mut r=WinRect{left:0,top:0,right:0,bottom:0};
    unsafe { if GetClientRect(hwnd,&mut r)==0{return None;} Some(Native{size:((r.right-r.left).max(0) as u32,(r.bottom-r.top).max(0) as u32),dpi:GetDpiForWindow(hwnd),visible:IsWindowVisible(hwnd)!=0,mini:IsIconic(hwnd)!=0,hwnd}) }
}
fn near(a:(u32,u32),b:(u32,u32))->bool { a.0.abs_diff(b.0)<=3 && a.1.abs_diff(b.1)<=3 }
fn request(w:&NativeWindow,t:(u32,u32)) { let _=w.request_inner_size(PhysicalSize::new(t.0,t.1)); }
#[derive(Clone,Copy,PartialEq,Eq,PartialOrd,Ord,Debug)] enum Verdict { Pass, Inconclusive, Fail }
impl Verdict { fn tag(self)->&'static str { match self {Self::Pass=>"PASS",Self::Fail=>"FAIL",Self::Inconclusive=>"INCONCLUSIVE"} } }
#[derive(Default)] struct Shared { stop:AtomicBool, pass:AtomicUsize, fail:AtomicUsize, inc:AtomicUsize }
#[derive(Clone,Copy,Debug)] struct Sample { seq:u64, size:(u32,u32), layout:bool, image:bool, ppp:f32 }
#[derive(Clone,Copy,PartialEq,Eq)] enum Phase { Boot, Resize, Burst, WaitMin, MinHold, Restore, WaitHide, HideHold, Show, Done }
struct Fixture {
    out:Arc<Shared>, w:Option<Arc<NativeWindow>>, sample:Option<Sample>, phase:Phase,
    since:Instant, after_frame:u64, stable:Option<Sample>, targets:Vec<(u32,u32)>, idx:usize,
    target:(u32,u32), seq_verdict:Verdict, seq_ok:usize, mini_verdict:Verdict, hide_verdict:Verdict,
    setups:u32,ticks:u32,rests:u32,sleeps:u32,awakes:u32, base:(u32,u32,u32,u32),
    image:Option<ImageId>, old_image:Option<ImageId>,
}
impl Fixture {
    fn new(out:Arc<Shared>)->Self { Self{out,w:None,sample:None,phase:Phase::Boot,since:Instant::now(),after_frame:0,stable:None,targets:Vec::new(),idx:0,target:(0,0),seq_verdict:Verdict::Pass,seq_ok:0,mini_verdict:Verdict::Pass,hide_verdict:Verdict::Pass,setups:0,ticks:0,rests:0,sleeps:0,awakes:0,base:(0,0,0,0),image:None,old_image:None} }
    fn report(&self,name:&str,v:Verdict,why:&str) {
        let n=match v {Verdict::Pass=>&self.out.pass,Verdict::Fail=>&self.out.fail,Verdict::Inconclusive=>&self.out.inc};
        n.fetch_add(1,Ordering::SeqCst);println!("{} {} {}",v.tag(),name,why);
    }
    fn enter(&mut self,p:Phase) { self.phase=p;self.since=Instant::now();self.after_frame=self.sample.map_or(0,|s|s.seq);self.stable=None; }
    fn settled(&mut self,n:Native,target:Option<(u32,u32)>)->Option<Sample> {
        let s=self.sample?;
        if !n.visible || n.mini || n.size.0==0 || n.size.1==0 || s.seq<=self.after_frame || !near(s.size,n.size) || target.is_some_and(|t|!near(n.size,t)) {self.stable=None;return None;}
        if let Some(old)=self.stable { if old.seq!=s.seq && near(old.size,s.size) {return Some(s);} }
        self.stable=Some(s);None
    }
    fn bounds(&self,w:&NativeWindow)->Vec<(u32,u32)> {
        let scale=w.scale_factor(); if !scale.is_finite() || scale<=0. {return vec![];}
        let Some(m)=w.current_monitor().or_else(||w.primary_monitor()) else{return vec![];};
        let d=m.size(); let mw=((d.width as f64/scale) as u32).saturating_sub(100).min(800);let mh=((d.height as f64/scale) as u32).saturating_sub(100).min(560);
        if mw<400||mh<310 {return vec![];}
        let to_px=|x:u32,y:u32|((x as f64*scale).round() as u32,(y as f64*scale).round() as u32);
        let mut v=vec![to_px(320,240),to_px(mw,mh),to_px(352,264),to_px((mw+320)/2,(mh+240)/2)];
        let mut seed=0x5a17_2026_u32;
        let mut rand=||{seed^=seed<<13;seed^=seed>>17;seed^=seed<<5;seed};
        for _ in 0..8 {let x=320+rand()%(mw-320+1);let y=240+rand()%(mh-240+1);v.push(to_px(x,y));}
        v
    }
    fn resize_next(&mut self,w:&NativeWindow) {
        if self.idx==self.targets.len() {
            let v=if self.seq_ok==0 {self.seq_verdict.max(Verdict::Inconclusive)}else{self.seq_verdict};
            self.report("resize-seeded-and-min-bounds",v,&format!("confirmed={}/{} seed=0x5a172026",self.seq_ok,self.targets.len()));
            self.burst(w);return;
        }
        self.target=self.targets[self.idx];self.enter(Phase::Resize);request(w,self.target);
        println!("DETAIL resize request index={} target={:?}",self.idx,self.target);
    }
    fn burst(&mut self,w:&NativeWindow) {
        if self.targets.len()<2 {self.report("burst-final-size",Verdict::Inconclusive,"monitor bounds unavailable or too small");self.minimize(w);return;}
        self.target=self.targets[1];self.enter(Phase::Burst);
        for &t in self.targets.iter().rev().take(8) {request(w,t);}
        request(w,self.target);println!("DETAIL burst-final request target={:?}",self.target);
    }
    fn baseline(&mut self,w:&NativeWindow) {self.targets=self.bounds(w);self.idx=0;self.resize_next(w);}
    fn minimize(&mut self,w:&NativeWindow) {self.base=(self.ticks,self.rests,self.sleeps,self.awakes);self.enter(Phase::WaitMin);w.set_minimized(true);}
    fn restore(&mut self,w:&NativeWindow) {self.enter(Phase::Restore);w.set_minimized(false);w.request_redraw();}
    fn hide(&mut self,ctx:&mut Context) {self.base=(self.ticks,self.rests,self.sleeps,self.awakes);self.old_image=self.image;self.enter(Phase::WaitHide);ctx.hide_window();}
    fn show(&mut self,ctx:&mut Context) {self.enter(Phase::Show);ctx.show_window();}
    fn finish(&mut self,ctx:&mut Context) {self.enter(Phase::Done);ctx.host_commands.push(HostCommand::Close);}
    fn load_image(&mut self,ctx:&mut Context) {self.image=Some(ctx.add_image(2,2,vec![255,0,0,255,0,255,0,255,0,0,255,255,255,255,255,255]));}
    fn drive(&mut self,ctx:&mut Context) {
        let Some(w)=self.w.clone() else{return;};
        let Some(n)=native_window(&w) else {return;};
        let secs=self.since.elapsed().as_secs_f64();
        match self.phase {
            Phase::Boot=>{if let Some(s)=self.settled(n,None) {self.report("native-hwnd-dpi-layout",if s.layout{Verdict::Pass}else{Verdict::Fail},&format!("hwnd={} actual={:?} dpi={} ppp={} graphics={}",n.hwnd,n.size,n.dpi,s.ppp,ctx.graphics));self.baseline(&w);}
                else if secs>8. {self.report("native-hwnd-dpi-layout",Verdict::Inconclusive,"no stable visible client frame");self.baseline(&w);}}
            Phase::Resize=>{if let Some(s)=self.settled(n,Some(self.target)) {self.seq_ok+=1;if !s.layout{self.seq_verdict=Verdict::Fail;}
                println!("DETAIL resize result={} index={} actual={:?} dpi={} ppp={}",if s.layout{"PASS"}else{"FAIL"},self.idx,n.size,n.dpi,s.ppp);self.idx+=1;self.resize_next(&w);}
                else if secs>3. {self.seq_verdict=self.seq_verdict.max(Verdict::Inconclusive);println!("DETAIL resize result=INCONCLUSIVE index={} target={:?} actual={:?} (OS may constrain request)",self.idx,self.target,n.size);self.idx+=1;self.resize_next(&w);}}
            Phase::Burst=>{if let Some(s)=self.settled(n,Some(self.target)){self.report("burst-final-size",if s.layout{Verdict::Pass}else{Verdict::Fail},&format!("final={:?}",s.size));self.minimize(&w);} else if secs>5. {self.report("burst-final-size",Verdict::Inconclusive,"last size did not settle to requested dimensions");self.minimize(&w);}}
            Phase::WaitMin=>{if n.mini&&n.visible{self.enter(Phase::MinHold);}else if secs>5. {self.mini_verdict=Verdict::Inconclusive;println!("DETAIL native minimize not confirmed visible+iconic");self.restore(&w);}}
            Phase::MinHold=>{if !n.mini||!n.visible{self.mini_verdict=self.mini_verdict.max(Verdict::Inconclusive);self.restore(&w);}
                else if self.sleeps!=self.base.2 || self.rests>self.base.1+1 {self.mini_verdict=Verdict::Fail;self.restore(&w);}
                else if secs>=22. && self.rests==self.base.1+1 && self.ticks>self.base.0 {self.restore(&w);}
                else if secs>26. {self.mini_verdict=Verdict::Fail;println!("DETAIL minimized callbacks expected rest=1,ticks>0,sleep=0");self.restore(&w);}}
            Phase::Restore=>{if let Some(s)=self.settled(n,None){if !s.layout||self.awakes!=self.base.3{self.mini_verdict=Verdict::Fail;}self.report("minimize-rest-restore",self.mini_verdict,&format!("ticks={} rest={} sleep={} awake={}",self.ticks-self.base.0,self.rests-self.base.1,self.sleeps-self.base.2,self.awakes-self.base.3)); self.hide(ctx);}
                else if secs>6. {self.report("minimize-rest-restore",self.mini_verdict.max(Verdict::Inconclusive),"native restored frame not confirmed");self.show(ctx); self.hide_verdict=Verdict::Inconclusive;}}
            Phase::WaitHide=>{if !n.visible{self.enter(Phase::HideHold);}else if secs>5. {self.hide_verdict=Verdict::Inconclusive;self.show(ctx);}}
            Phase::HideHold=>{if n.visible{self.hide_verdict=Verdict::Inconclusive;self.show(ctx);}
                else if self.sleeps>self.base.2+1{self.hide_verdict=Verdict::Fail;self.show(ctx);}
                else if secs>=6.&&self.sleeps==self.base.2+1&&self.ticks>self.base.0&&self.image.is_none(){self.show(ctx);}
                else if secs>10. {self.hide_verdict=Verdict::Fail;println!("DETAIL hidden sleep/ticks/image cleanup unconfirmed");self.show(ctx);}}
            Phase::Show=>{if let Some(s)=self.settled(n,None){if !s.layout || self.setups!=1 {self.hide_verdict=Verdict::Fail;}
                if self.hide_verdict!=Verdict::Inconclusive && (self.sleeps!=self.base.2+1||self.awakes!=self.base.3+1||self.image==self.old_image||!s.image){self.hide_verdict=Verdict::Fail;}
                self.report("hide-sleep-show-rehydrate",self.hide_verdict,&format!("setup={} sleep={} awake={} bitmap_reallocated={}",self.setups,self.sleeps-self.base.2,self.awakes-self.base.3,self.image!=self.old_image));self.finish(ctx);}
                else if secs>8. {self.report("hide-sleep-show-rehydrate",self.hide_verdict.max(Verdict::Inconclusive),"restored client frame did not settle");self.finish(ctx);}}
            Phase::Done=>{}
        }
    }
}
impl App for Fixture {
    fn zoom(&self)->f32{ZOOM}
    fn host_window(&mut self,w:Arc<NativeWindow>){self.w=Some(w);}
    fn window_dropped(&mut self){self.w=None;}
    fn minimized_interval(&self)->Option<Duration>{Some(Duration::from_millis(120))}
    fn minimized_update(&mut self){self.ticks+=1;}
    fn rest(&mut self,_:&mut Context){self.rests+=1;println!("DETAIL App::rest count={}",self.rests);}
    fn sleep(&mut self,_:&mut Context){self.sleeps+=1;self.image=None;println!("DETAIL App::sleep count={}",self.sleeps);}
    fn awake(&mut self,c:&mut Context){self.awakes+=1;self.load_image(c);println!("DETAIL App::awake count={}",self.awakes);}
    fn setup(&mut self,c:&mut Context){self.setups+=1;self.load_image(c);if let Some(wake)=c.waker(){let out=self.out.clone();std::thread::spawn(move||{while !out.stop.load(Ordering::SeqCst){std::thread::sleep(Duration::from_millis(100));wake.wake();}});}else{self.report("native-waker",Verdict::Inconclusive,"no native waker");self.finish(c);}}
    fn woken(&mut self,c:&mut Context){self.drive(c);}
    fn closed(&mut self){self.out.stop.store(true,Ordering::SeqCst);}
    fn update(&mut self,c:&mut Context,_:&FrameInfo){
        let Some(w)=self.w.as_ref() else{return;};
        let area=c.screen.shrink(16.);
        let button=Panel::new("native-stress-panel",area).show(c,|ui|{ui.heading("Synthetic fixture");ui.button("Test control").rect});
        if let Some(id)=self.image{c.background().image(Rect::from_min_size(vec2(1.,1.),vec2(12.,12.)),0.,id,Rect::from_min_size(vec2(0.,0.),vec2(1.,1.)),Color::WHITE);}
        if let Some(n)=native_window(w){let size=w.inner_size();let ppp=c.pixels_per_point;let scale=w.scale_factor() as f32;
            let room=(size.width as f32/MIN.0).min(size.height as f32/MIN.1)/scale;
            let expected=scale*ZOOM.min(room.max(1.));
            let valid=scale.is_finite()&&scale>0.&&ppp.is_finite()&&ppp>0.&&n.dpi>0&&((n.dpi as f32/96.)-scale).abs()<0.03&&(ppp-expected).abs()<0.015
                &&near((size.width,size.height),n.size)&&(c.screen.width()*ppp-size.width as f32).abs()<2.&&(c.screen.height()*ppp-size.height as f32).abs()<2.
                &&button.min.x>=area.min.x-1.&&button.min.y>=area.min.y-1.&&button.max.x<=area.max.x+1.&&button.max.y<=area.max.y+1.&&button.width()>0.&&button.height()>0.;
            self.sample=Some(Sample{seq:c.frame,size:(size.width,size.height),layout:valid,image:self.image.is_some(),ppp});}
        c.request_repaint_after(Duration::from_millis(80));
    }
}
pub fn main(){
    let out=Arc::new(Shared::default());
    std::thread::spawn(||{std::thread::sleep(Duration::from_secs(135));eprintln!("INCONCLUSIVE native-event-loop-watchdog 135s exceeded");std::process::exit(124);});
    let r=run(Options{title:"Isolated native stress fixture".into(),size:(640.,420.),min_size:MIN,visible:true,..Default::default()},Fixture::new(out.clone()));
    if let Err(e)=r{eprintln!("INCONCLUSIVE native run error {e}");std::process::exit(2);}
    let (p,f,i)=(out.pass.load(Ordering::SeqCst),out.fail.load(Ordering::SeqCst),out.inc.load(Ordering::SeqCst));
    println!("SUMMARY native-stress pass={p} fail={f} inconclusive={i} expected_families=5");
    std::process::exit(if f>0{1}else if i>0||p!=5{2}else{0});
}
}
