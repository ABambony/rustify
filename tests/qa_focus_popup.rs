use rust_glass::prelude::*;
use rust_glass::input::{Event, Key, Modifiers};
use rust_glass::accessibility::Action;
use rust_glass::widgets::popup::Bubble;

fn frame<R>(c: &mut Context, ev: &[Event], draw: impl FnOnce(&mut Context)->R) -> R {
    let t=c.time+1.0/60.0;
    c.begin_frame(vec2(400.0,300.0),1.0,t,ev);
    let r=draw(c);
    c.end_frame();
    r
}
fn under()->Id { Id::new("qa-under") }
fn choice()->Id { Id::new("qa-choice") }
fn bubble_frame(c:&mut Context, ev:&[Event], open:bool)->(Response,Option<Response>,Option<Rect>){
    frame(c,ev,|c|{
        let l=c.layer(Id::new("qa-base-layer"),Order::Content);
        let full=rect(100.0,65.0,200.0,170.0);
        let low=c.interact(under(),full,c.screen,l,Sense::Click);
        let mut item=None;
        let shape=Bubble{id:Id::new("qa-bubble"), anchor:rect(188.0,138.0,24.0,24.0),full,open,pad:8.0}.show(c,|ui|{
            item=Some(ui.add(Button::new("Choice").id(choice()).width(140.0)));
        });
        (low,item,shape)
    })
}
#[test]
fn closing_bubble_is_picture_not_pointer_blocker(){
    let mut c=Context::new();
    for _ in 0..90 { bubble_frame(&mut c,&[],true); }
    let opened=bubble_frame(&mut c,&[],true);
    let menu_center=opened.1.unwrap().rect.center();
    bubble_frame(&mut c,&[Event::PointerMoved(menu_center),Event::PointerDown],true);
    let r=bubble_frame(&mut c,&[Event::PointerUp],true);
    assert!(r.1.unwrap().clicked&&!r.0.clicked,"open popup must take own item click");
    let p=vec2(200.0,150.0);
    bubble_frame(&mut c,&[Event::PointerMoved(p),Event::PointerDown],true);
    let r=bubble_frame(&mut c,&[Event::PointerUp],true);
    assert!(!r.0.clicked,"fully open overlay blocks background");
    let closed=bubble_frame(&mut c,&[],false);
    assert!(closed.2.is_some_and(|r|r.contains(p)),"fixture requires closing animation still covering pointer");
    bubble_frame(&mut c,&[Event::PointerDown],false);
    let during=bubble_frame(&mut c,&[Event::PointerUp],false);
    for _ in 0..90 { bubble_frame(&mut c,&[],false); }
    bubble_frame(&mut c,&[Event::PointerDown],false);
    let after=bubble_frame(&mut c,&[Event::PointerUp],false);
    assert!(after.0.clicked,"underlying target works after animation");
    assert!(during.0.clicked,"closing bubble is documented as picture-only; blocked during={during:?}, after={after:?}");
}
#[test]
fn closing_bubble_no_actionable_accessibility_ghost(){
    let mut c=Context::new(); c.set_accessibility(true);
    for _ in 0..90 { bubble_frame(&mut c,&[],true); }
    let node=c.access_nodes().iter().find(|n|n.id==choice()).expect("open item node");
    assert!(node.focusable&&!node.disabled,"open item must be actionable");
    let r=bubble_frame(&mut c,&[Event::Access(choice(),Action::Click)],true);
    assert!(r.1.unwrap().clicked,"open item receives its own AX action");
    let r=bubble_frame(&mut c,&[],false);
    assert!(r.2.is_some()&&r.1.is_some(),"needs one transition frame with ghost content");
    let node=c.access_nodes().iter().find(|n|n.id==choice()).cloned();
    assert!(node.as_ref().is_none_or(|n|n.disabled&&!n.focusable),"closing item still actionable to screen reader: {node:?}");
}
fn hidden_edit_frame(c:&mut Context,ev:&[Event],text:&mut String,hidden:bool)->Response {
    frame(c,ev,|c|{
        let layer=c.layer(Id::new("qa-edit-layer"),Order::Content);
        let mut ui=Ui::new(c,layer,Id::new("qa-edit-ui"),rect(20.0,20.0,300.0,100.0));
        if hidden { ui.hidden(|ui|ui.add(TextEdit::new(text).width(180.0))) }
        else {ui.add(TextEdit::new(text).width(180.0))}
    })
}
#[test]
fn hidden_textedit_rejects_pending_accessibility_setvalue(){
    let mut c=Context::new(); c.set_accessibility(true);
    let mut text="initial".to_string();
    let id=hidden_edit_frame(&mut c,&[],&mut text,false).id;
    let r=hidden_edit_frame(&mut c,&[Event::Access(id,Action::SetValue("visible control".into()))],&mut text,false);
    assert_eq!(text,"visible control"); assert!(r.changed);
    let r=hidden_edit_frame(&mut c,&[Event::Access(id,Action::SetValue("late request".into()))],&mut text,true);
    assert_eq!(r.id,id,"measurement keeps same stable identity");
    assert!(c.access_nodes().iter().all(|n|n.id!=id),"hidden view must not emit AX node");
    assert_eq!(text,"visible control","hidden prep view must not process pending AX edits");
}
fn clipped_frame(c:&mut Context,ev:&[Event],hidden:bool,clip:bool)->(Response,Response) {
    frame(c,ev,|c|{
        let area=rect(60.0,70.0,180.0,80.0);
        let l=c.layer(Id::new("qa-clip-under-layer"),Order::Content);
        let low=c.interact(under(),area,c.screen,l,Sense::Click);
        let top=c.layer(Id::new("qa-clip-top-layer"),Order::Popup);
        let mut ui=Ui::new(c,top,Id::new("qa-clip-ui"),area);
        if clip {ui.clip=rect(60.0,70.0,60.0,80.0);}
        let b=if hidden {ui.hidden(|ui|ui.add(Button::new("Top").id(choice()).width(160.0)))}else{ui.add(Button::new("Top").id(choice()).width(160.0))};
        (low,b)
    })
}
#[test]
fn partial_clip_routes_inside_to_widget_outside_to_underlay(){
    let mut c=Context::new();
    let r=clipped_frame(&mut c,&[],false,true).1.rect;
    let inside=vec2(90.0,r.center().y); let outside=vec2(170.0,r.center().y);
    for (p,want) in [(inside,(false,true)),(outside,(true,false))] {
        assert!(r.contains(p),"both points are inside real button before clipping");
        clipped_frame(&mut c,&[Event::PointerMoved(p),Event::PointerDown],false,true);
        let got=clipped_frame(&mut c,&[Event::PointerUp],false,true);
        assert_eq!((got.0.clicked,got.1.clicked),want,"position {p:?}");
    }
}
#[test]
fn hidden_measurement_never_steals_click_or_ax_node(){
    let mut c=Context::new(); c.set_accessibility(true);
    let p=clipped_frame(&mut c,&[],true,false).1.rect.center();
    assert!(c.access_nodes().iter().all(|n|n.id!=choice()));
    clipped_frame(&mut c,&[Event::PointerMoved(p),Event::PointerDown],true,false);
    let r=clipped_frame(&mut c,&[Event::PointerUp],true,false);
    assert!(r.0.clicked&&!r.1.clicked,"hidden measurement does not intercept pointer");
    clipped_frame(&mut c,&[],false,false);
    assert!(c.access_nodes().iter().any(|n|n.id==choice()&&n.focusable));
    clipped_frame(&mut c,&[Event::PointerDown],false,false);
    let r=clipped_frame(&mut c,&[Event::PointerUp],false,false);
    assert!(!r.0.clicked&&r.1.clicked,"visible positive control");
}
fn modal_frame(c:&mut Context,ev:&[Event],open:&mut bool)->(Response,Option<Response>){
    frame(c,ev,|c|{
        let layer=c.layer(Id::new("qa-modal-bg"),Order::Content);
        let mut ui=Ui::new(c,layer,Id::new("qa-modal-bg-ui"),rect(0.0,0.0,100.0,60.0));
        let bg=ui.add(Button::new("Background").id(under()).width(100.0));
        let mut answer=None;
        modal(ui.ctx,Id::new("qa-modal"),open,230.0,|ui|{
            answer=Some(ui.add(Button::new("Inside modal").id(choice()).width(130.0)));
        });
        (bg,answer)
    })
}
#[test]
fn modal_keyboard_loop_does_not_activate_background(){
    let mut c=Context::new(); c.set_accessibility(true); let mut open=false;
    modal_frame(&mut c,&[],&mut open);
    modal_frame(&mut c,&[Event::Key(Key::Tab)],&mut open);
    let r=modal_frame(&mut c,&[Event::Key(Key::Enter)],&mut open); assert!(r.0.clicked,"background works alone");
    open=true;
    for _ in 0..90 { modal_frame(&mut c,&[],&mut open); }
    modal_frame(&mut c,&[Event::Access(choice(),Action::Focus)],&mut open);
    assert_eq!(c.key_focus(),Some(choice()));
    let r=modal_frame(&mut c,&[Event::Key(Key::Enter)],&mut open);
    assert!(r.1.unwrap().clicked&&!r.0.clicked,"inner keyboard target works");
    modal_frame(&mut c,&[Event::Key(Key::Tab)],&mut open);
    let focus=c.key_focus();
    let r=modal_frame(&mut c,&[Event::Key(Key::Enter)],&mut open);
    assert_eq!((focus,r.0.clicked,r.1.unwrap().clicked),(Some(choice()),false,true),"modal has one enabled control; Tab must wrap inside, not activate covered background");
}
fn bid(i:usize)->Id{Id::new(("qa-random-focus",i))}
fn next(s:&mut u64)->u64{*s=s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);*s>>32}
fn focus_frame(c:&mut Context,ev:&[Event],vis:&[usize])->Vec<usize>{
    frame(c,ev,|c|{
        let l=c.layer(Id::new("qa-random-layer"),Order::Content);
        let mut ui=Ui::new(c,l,Id::new("qa-random-ui"),rect(10.0,10.0,180.0,290.0));
        let mut got=Vec::new();
        for &i in vis {if ui.add(Button::new("Visible").id(bid(i)).width(100.0)).clicked{got.push(i);}}
        for i in 0..4 {if !vis.contains(&i){if ui.hidden(|ui|ui.add(Button::new("Hidden").id(bid(i)).width(100.0))).clicked{got.push(i);}}}
        got
    })
}
#[test]
fn randomized_stable_ids_tab_reflow_and_ax_click_routing(){
    const SEED:u64=0x5eeda11ce121225;
    let mut rng=SEED; let mut c=Context::new();c.set_accessibility(true);
    let mut want_focus:Option<usize>=None;
    for case in 0..96 {
        let mut order=vec![0usize,1,2,3];
        for j in (1..order.len()).rev(){let k=(next(&mut rng) as usize)%(j+1);order.swap(j,k);}
        order.truncate(1+(next(&mut rng) as usize)%4);
        let desc=format!("seed={SEED:#x} case={case} visible={order:?}");
        let got=focus_frame(&mut c,&[],&order); assert!(got.is_empty(),"idle click: {desc}");
        want_focus=want_focus.filter(|i|order.contains(i));
        assert_eq!(c.key_focus(),want_focus.map(bid),"after reflow {desc}");
        for i in 0..4 {let node=c.access_nodes().iter().find(|n|n.id==bid(i));assert_eq!(node.is_some(),order.contains(&i),"AX presence {desc} id={i}");if let Some(n)=node{assert!(n.focusable&&!n.disabled,"enabled AX {desc} id={i}");}}
        let mut clicks=Vec::new();
        let events=match next(&mut rng)%4 {
            0|1=>{
                let back=next(&mut rng)%2==1;
                let k=match want_focus.and_then(|i|order.iter().position(|x|*x==i)){
                    Some(j) if back=>(j+order.len()-1)%order.len(),Some(j)=>(j+1)%order.len(),None if back=>order.len()-1,None=>0};
                want_focus=Some(order[k]);
                vec![Event::Modifiers(Modifiers{shift:back,..Default::default()}),Event::Key(Key::Tab),Event::Modifiers(Default::default())]
            }
            2=>{clicks.extend(want_focus);vec![Event::Key(if next(&mut rng)%2==0{Key::Enter}else{Key::Space})]}
            _=>{let i=order[next(&mut rng) as usize%order.len()];clicks.push(i);vec![Event::Access(bid(i),Action::Click)]}
        };
        let got=focus_frame(&mut c,&events,&order);
        assert_eq!(got,clicks,"click routing {desc} events={events:?}");
        assert_eq!(c.key_focus(),want_focus.map(bid),"focus routing {desc} events={events:?}");
    }
    println!("seed={SEED:#x} cases=96 focus/reflow/AX");
}

#[test]
fn randomized_focus_loss_and_pointer_cancel_never_invent_clicks(){
    const SEED:u64=0xfeed121225a11;
    let mut rng=SEED;
    let mut c=Context::new();
    let p=clipped_frame(&mut c,&[],false,false).1.rect.center();
    for case in 0..48 {
        clipped_frame(&mut c,&[Event::Focus(true),Event::PointerMoved(p)],false,false);
        let kind=next(&mut rng)%3;
        let batch=next(&mut rng)%2==0;
        let end=match kind {
            0=>vec![Event::Focus(false),Event::PointerUp],
            1=>vec![Event::PointerCanceled,Event::PointerUp],
            _=>vec![Event::PointerUp,Event::Focus(false)],
        };
        let mut all=vec![Event::PointerDown];
        let mut count=0;
        if batch {all.extend(end); let r=clipped_frame(&mut c,&all,false,false); count+=r.1.clicked as usize; assert!(!r.0.clicked);}
        else {let r=clipped_frame(&mut c,&all,false,false);count+=r.1.clicked as usize;assert!(!r.0.clicked);let r=clipped_frame(&mut c,&end,false,false);count+=r.1.clicked as usize;assert!(!r.0.clicked);}
        for _ in 0..4 {let r=clipped_frame(&mut c,&[],false,false);count+=r.1.clicked as usize;assert!(!r.0.clicked);}
        assert_eq!(count,if kind==2{1}else{0},"seed={SEED:#x} case={case} order={kind} batched={batch}");
        clipped_frame(&mut c,&[Event::Focus(true)],false,false);
        clipped_frame(&mut c,&[Event::PointerDown],false,false);
        let r=clipped_frame(&mut c,&[Event::PointerUp],false,false);
        assert!(r.1.clicked&&!r.0.clicked,"fresh click after OS focus returns seed={SEED:#x} case={case}");
    }
    println!("seed={SEED:#x} cases=48 cancellation/release/focus");
}
