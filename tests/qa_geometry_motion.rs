use rust_glass::animation::SpringRect;
use rust_glass::input::{Event, Key};
use rust_glass::prelude::*;
use rust_glass::text::TextEngine;
struct Rng(u32);
impl Rng {
    fn next(&mut self)->u32 { let mut x=self.0; x^=x<<13;x^=x>>17;x^=x<<5;self.0=x;x }
    fn range(&mut self,n:u32)->u32 { self.next()%n }
    fn coord(&mut self)->f32 { (self.range(8192) as f32-4096.0)/8.0 }
}
fn near(a:f32,b:f32,eps:f32,why:&str){
    assert!(a.is_finite()&&b.is_finite()&&(a-b).abs()<=eps,"{why}: actual={a}, expected={b}, tolerance={eps}");
}
fn finite_rect(r:Rect){
    for v in [r.left(),r.top(),r.right(),r.bottom()]{assert!(v.is_finite(),"{r:?}");}
    assert!(r.width()>=0.0&&r.height()>=0.0,"{r:?}");
}
#[test]
fn randomized_rect_intersection_clamp_and_pixel_snap(){
    let mut rng=Rng(0xA93D_71C5);
    let scale=[1.0,1.25,1.5,1.75,2.0,2.75];
    for case in 0..384 {
        let x=rng.coord();let y=rng.coord();
        let a=rect(x,y,(rng.range(2048)+1) as f32/8.0,(rng.range(2048)+1) as f32/8.0);
        let b=rect(x+rng.coord()/4.0,y+rng.coord()/4.0,(rng.range(1536)+1) as f32/8.0,(rng.range(1536)+1) as f32/8.0);
        assert!(a.contains(a.min),"case={case}");
        assert!(a.contains(a.center()),"case={case}");
        assert!(!a.contains(vec2(a.right(),a.center().y)));
        assert!(!a.contains(vec2(a.center().x,a.bottom())));
        let i=a.intersect(b);
        assert_eq!(i,b.intersect(a),"case={case}");
        assert_eq!(a.intersects(&b),i.is_positive(),"case={case}");
        if i.is_positive(){
            assert!(a.contains(i.center())&&b.contains(i.center()));
            assert!(i.width()<=a.width()&&i.width()<=b.width());
            assert!(i.height()<=a.height()&&i.height()<=b.height());
        }
        let u=a.union(b);
        assert_eq!(Rect::NOTHING.union(a),a);
        assert_eq!(u,b.union(a));
        assert!(u.contains(a.center())&&u.contains(b.center()));
        let moved=a.clamp_inside(b);
        near(moved.width(),a.width(),0.001,"clamp width");
        near(moved.height(),a.height(),0.001,"clamp height");
        assert!(b.contains(moved.min),"case={case}, {moved:?} {b:?}");
        if a.width()<=b.width(){assert!(moved.right()<=b.right()+0.001);}
        if a.height()<=b.height(){assert!(moved.bottom()<=b.bottom()+0.001);}
        let ppp=scale[case%scale.len()];
        let s=a.snap(ppp);finite_rect(s);
        for (actual,original) in [(s.left(),a.left()),(s.top(),a.top()),(s.right(),a.right()),(s.bottom(),a.bottom())] {
            near(actual*ppp,(actual*ppp).round(),0.001,"pixel");
            near(actual,original,0.5/ppp+0.001,"snap distance");
        }
        let twice=s.snap(ppp);
        near(twice.left(),s.left(),0.001,"idempotent snap");near(twice.top(),s.top(),0.001,"idempotent snap");
        near(twice.right(),s.right(),0.001,"idempotent snap");near(twice.bottom(),s.bottom(),0.001,"idempotent snap");
    }
}
#[test]
fn degenerate_and_touching_rectangles_never_overlap(){
    let outer=rect(0.0,0.0,100.0,100.0);
    assert!(outer.intersects(&rect(25.0,25.0,1.0,1.0)));
    for r in [rect(25.0,25.0,0.0,10.0),rect(25.0,25.0,10.0,0.0),rect(25.0,25.0,0.0,0.0),rect(100.0,20.0,10.0,10.0),rect(20.0,100.0,10.0,10.0)]{
        assert!(!outer.intersect(r).is_positive(),"{r:?}");
        assert!(!outer.intersects(&r),"empty overlap: {r:?}");
        assert!(!r.intersects(&outer),"asymmetric empty overlap: {r:?}");
    }
}
#[test]
fn randomized_spring_partition_retarget_and_long_frame(){
    let mut rng=Rng(0xC075_8A31);
    for case in 0..128 {
        let start=rng.coord()/2.0;let target=rng.coord()/2.0;
        let tuning=Tuning::new(0.14+rng.range(750) as f32/1000.0,0.30+rng.range(701) as f32/1000.0);
        let dt=std::array::from_fn::<_,8,_>(|_|(rng.range(96)+1) as f32/1024.0);
        let total:f32=dt.iter().sum();
        let mut single=Spring::new(start);let mut split=Spring::new(start);
        single.step_within(target,tuning,total,0.0);
        for d in dt {split.step_within(target,tuning,d,0.0);assert!(split.value.is_finite(),"case={case}");assert!(split.velocity.is_finite(),"case={case}");}
        near(single.value,split.value,0.008,"frame partition");near(single.velocity,split.velocity,0.1,"velocity partition");
        let previous=split;let reversed=start-40.0;
        split.step_within(reversed,tuning,0.0,0.0);
        near(split.value,previous.value,0.001,"interrupt at dt=0");near(split.velocity,previous.velocity,0.01,"interrupt velocity");
        assert!(!split.step(reversed,tuning,12.0),"did not settle after a long frame, case={case}");
        assert_eq!(split.value,reversed);assert_eq!(split.velocity,0.0);
        let mut fresh=Spring::default();assert!(!fresh.step(target,tuning,0.001));assert_eq!(fresh.value,target);
        let mut shape=SpringRect::new(rect(-10.0,10.0,2.0,300.0));
        let destination=rect(100.0,20.0,300.0,2.0);
        for d in dt {shape.step(destination,Tuning::BOUNCY,Tuning::BOUNCY,d);assert!(shape.rect().is_positive(),"case={case}");finite_rect(shape.rect());}
        assert!(!shape.step(destination,tuning,tuning,12.0));assert_eq!(shape.rect(),destination);
    }
}
#[test]
fn irregular_context_clock_respects_reduced_motion(){
    let tuning=Tuning::new(0.60,0.35);
    let intervals=[0.0,0.001,1.0/144.0,0.018,4.0,0.009,0.08];
    let mut peaks=[0.0_f32;2];
    for reduced in [false,true]{
        let mut ctx=Context::new();ctx.theme.reduce_motion=reduced;
        let id=Id::new("stress-animated");ctx.set(id,Spring::new(0.0));
        if reduced {let effective=ctx.tuning(tuning);assert!(effective.response<=0.25);assert_eq!(effective.damping,1.0);}
        let mut now=0.0;
        for n in 0..168 {
            let elapsed=intervals[n%intervals.len()];now+=elapsed;
            ctx.begin_frame(vec2(800.0,480.0),1.25,now,&[]);
            near(ctx.dt,(elapsed as f32).min(1.0/24.0),0.00001,"clamped context clock");
            let x=ctx.animate(id,1.0,tuning);assert!(x.is_finite());
            if reduced {assert!((-0.0001..=1.0001).contains(&x),"{x}");}
            let peak=&mut peaks[usize::from(reduced)];*peak=peak.max(x);ctx.end_frame();
        }
        let stored:Spring=ctx.get(id);assert_eq!(stored.value,1.0);assert_eq!(stored.velocity,0.0);
    }
    assert!(peaks[0]>1.10,"normal-motion positive control");assert!(peaks[1]<=1.0001,"reduced-motion overshoot");
}
#[test]
fn narrow_and_unicode_text_preserves_valid_utf8_hit_boundaries(){
    let mut rng=Rng(0xFA71_0413);let mut text=TextEngine::new();
    let tokens=["a","Ж","界","🙂","e\u{301}","שלום","\n"," "];
    let explicit=["","A","a\n","a\n\n","a\r\nЖ","\u{301}","abc שלום 123"];
    let widths=[0.5,1.0,7.0,18.0,53.0,180.0];
    for case in 0..144{
        let mut generated=String::new();
        let s=if case<explicit.len(){explicit[case]}else{for _ in 0..rng.range(18){generated.push_str(tokens[rng.range(tokens.len() as u32) as usize]);}generated.as_str()};
        let width=widths[case%widths.len()];let style=TextStyle::new(14.0).wrap(width);let layout=text.layout(s,&style);
        assert!(layout.size.x.is_finite()&&layout.size.x>=0.0);assert!(layout.size.y.is_finite()&&layout.size.y>0.0);
        let boundaries=s.char_indices().map(|(i,_)|i).chain(std::iter::once(s.len()));
        for i in boundaries{
            let (x,y,h)=layout.caret(i);assert!(x.is_finite()&&y.is_finite()&&h.is_finite()&&h>0.0);
            let index=layout.hit(vec2(x,y+h*0.5));
            assert!(index<=s.len()&&s.is_char_boundary(index),"case={case}, text={s:?}, source={i}, hit={index}");
            if let Some((left,right))=layout.span(i,s.len()){assert!(left.is_finite()&&right.is_finite());assert!(left<=right,"{s:?} {left} {right}");}
        }
        for _ in 0..12 {
            let p=vec2(rng.coord()/2.0,(rng.range(1000) as f32/1000.0)*(layout.size.y+20.0)-10.0);
            let i=layout.hit(p);assert!(i<=s.len()&&s.is_char_boundary(i),"case={case}, {s:?}, point={p:?}, hit={i}");
        }
        let again=text.layout(s,&style);assert_eq!(layout.size,again.size);assert_eq!(layout.hit(Vec2::ZERO),again.hit(Vec2::ZERO));
    }
    let single=text.layout("X",&TextStyle::new(16.0));assert_eq!(single.hit(vec2(-100.0,2.0)),0);assert_eq!(single.hit(vec2(1000.0,2.0)),1);
}
#[test]
fn narrow_layout_real_buttons_and_segmented_control_remain_finite(){
    let mut rng=Rng(0x09CB_DE72);let mut ctx=Context::new();
    let labels=["","e\u{301}","界","שלום","🙂"];
    let narrow=[0.5,1.0,3.0,8.0,24.0,64.0,120.0,280.0];let scales=[1.0,1.25,1.5,2.0];let mut now=0.0;
    for n in 0..128{
        let width=narrow[n%narrow.len()];let ppp=scales[n%scales.len()];let spacing=rng.range(16) as f32/2.0;
        let limit=width*0.75;let label=labels[n%labels.len()];let mut selected=usize::MAX;now+=1.0/60.0;
        ctx.begin_frame(vec2(640.0,480.0),ppp,now,&[]);
        region(&mut ctx,"stress-widgets",rect(0.0,0.0,width,480.0),|ui|{
            ui.spacing=spacing;
            ui.with_max_width(limit,|column|{
                near(column.available_width(),limit,0.001,"column width");
                near(column.max_rect.left(),(width-limit)*0.5,0.001,"column center");
                let a=column.allocate(vec2(limit,2.25));let b=column.allocate(vec2(limit,3.75));finite_rect(a);finite_rect(b);
                near(b.top()-a.bottom(),spacing,1.0/ppp+0.001,"vertical spacing");
            });
            let button=ui.add(Button::new(label).plain().width(width));finite_rect(button.rect);
            near(button.rect.width(),width,1.0/ppp+0.001,"button width");assert!(!button.clicked());
            let segmented=ui.add(Segmented::new(&mut selected,&labels).width(width));finite_rect(segmented.rect);
            near(segmented.rect.width(),width,1.0/ppp+0.001,"segment width");assert_eq!(selected,labels.len()-1,"selection clamp");assert!(segmented.changed());
        });
        ctx.end_frame();
    }
    let mut selected=2;let mut id=Id::new("unset");
    for (n,ev) in [&[][..],&[Event::Key(Key::Left)][..]].into_iter().enumerate(){
        now+=1.0/60.0;if n==1{ctx.focus_with_keys(id);}
        ctx.begin_frame(vec2(640.0,480.0),1.0,now,ev);
        region(&mut ctx,"keyboard-segments",rect(0.0,0.0,320.0,80.0),|ui|{let r=ui.add(Segmented::new(&mut selected,&labels).width(300.0));id=r.id;});
        ctx.end_frame();
    }
    assert_eq!(selected,1);
}
fn clipped_frame(ctx:&mut Context,now:&mut f64,ppp:f32,clip:Rect,enabled:bool,events:&[Event])->bool{
    *now+=1.0/60.0;ctx.begin_frame(vec2(160.0,160.0),ppp,*now,events);
    let result=region(ctx,"clip-host",rect(0.0,0.0,160.0,160.0),|ui|{
        ui.clip=clip;ui.enabled=enabled;let id=ui.make_id("clip-button");ui.interact(id,rect(0.0,0.0,120.0,120.0),Sense::Click).clicked()
    });ctx.end_frame();result
}
#[test]
fn randomized_pointer_hits_obey_fractional_and_zero_area_clips(){
    let mut rng=Rng(0x7F09_1B85);let mut ctx=Context::new();let mut now=0.0;let scales=[1.0,1.25,1.5,2.0];let (mut positive,mut negative)=(0,0);let full=rect(0.0,0.0,120.0,120.0);
    for n in 0..120{
        let x=6.0+rng.range(80) as f32/4.0;let y=6.0+rng.range(80) as f32/4.0;
        let width=if n%11==0{0.0}else{0.5+rng.range(260) as f32/4.0};let height=0.5+rng.range(260) as f32/4.0;
        let clip=rect(x,y,width,height);let p=match n%6{0|5=>clip.center(),1=>vec2(clip.right(),clip.center().y),2=>vec2(clip.center().x,clip.bottom()),3=>vec2(clip.left()-0.25,clip.center().y),_=>vec2(clip.center().x,clip.top()-0.25)};
        let enabled=n%7!=0;let expected=enabled&&clip.is_positive()&&clip.contains(p)&&full.contains(p);if expected{positive+=1;}else{negative+=1;}let ppp=scales[n%scales.len()];
        assert!(!clipped_frame(&mut ctx,&mut now,ppp,clip,enabled,&[]));
        assert!(!clipped_frame(&mut ctx,&mut now,ppp,clip,enabled,&[Event::PointerMoved(p)]));
        assert!(!clipped_frame(&mut ctx,&mut now,ppp,clip,enabled,&[Event::PointerDown]));
        let clicked=clipped_frame(&mut ctx,&mut now,ppp,clip,enabled,&[Event::PointerUp]);
        assert_eq!(clicked,expected,"case={n}, clip={clip:?}, p={p:?}");
    }
    assert!(positive>=10&&negative>=10,"coverage control");
}
#[test]
fn segmented_empty_collection_does_not_index_missing_label(){
    let mut ctx=Context::new();let labels:&[&str]=&[];let mut selected=10;
    ctx.begin_frame(vec2(320.0,120.0),1.0,0.016,&[]);
    region(&mut ctx,"empty-segment",rect(0.0,0.0,200.0,100.0),|ui|{
        let r=ui.add(Segmented::new(&mut selected,labels).width(160.0));finite_rect(r.rect);assert_eq!(selected,0);assert!(!r.clicked());
    });ctx.end_frame();
}
