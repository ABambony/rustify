use rust_glass::{headless::Headless, paint::Feather, prelude::*};
fn host(case:&str,w:u32,h:u32)->Headless {
 let mut out=Headless::new(w,h,1.).unwrap_or_else(|e|panic!("QA_BACKEND_UNAVAILABLE {case}: {e}"));
 out.ctx.clear_color=Color::BLACK;
 out.set_full_redraw(false);
 println!("QA_RENDER_CASE {case} {w}x{h} backend={}",out.describe());
 out
}
fn pixel(p:&[u8],w:u32,x:u32,y:u32)->[u8;4] {
 let i=((y*w+x)*4) as usize; p[i..i+4].try_into().unwrap()
}
fn pixel_near(actual:[u8;4],want:[u8;4],tol:u8,case:&str){
 assert!(actual.iter().zip(want).all(|(a,b)|a.abs_diff(b)<=tol),"{case}: got {actual:?}, expected {want:?}");
}
fn same(a:&[u8],b:&[u8],tol:u8,case:&str){
 assert_eq!(a.len(),b.len(),"{case}: length");
 let misses=a.iter().zip(b).filter(|(x,y)|x.abs_diff(**y)>tol).count();
 let max=a.iter().zip(b).map(|(x,y)|x.abs_diff(*y)).max().unwrap_or(0);
 assert_eq!(misses,0,"{case}: {misses} channels differ by >{tol}, max {max}");
}
fn rgba(w:u32,h:u32,c:[u8;4])->Vec<u8>{c.repeat((w*h) as usize)}
fn uv()->Rect{rect(0.,0.,1.,1.)}
fn step(h:&mut Headless,a:&mut dyn App){h.step(a,0.,&[]);}
struct Lcg(u32);
impl Lcg {fn next(&mut self)->u32{self.0=self.0.wrapping_mul(1664525).wrapping_add(1013904223);self.0}}
struct Patch { x:f32, bright:bool }
impl App for Patch {fn update(&mut self,c:&mut Context,_:&FrameInfo){
 let mut p=c.background();
 p.fill(rect(12.,12.,24.,24.),0.,Color::hex(0x00ff00));
 p.fill(rect(self.x,40.,20.,16.),0.,if self.bright{Color::WHITE}else{Color::hex(0xff0000)});
}}
#[test]
fn partial_damage_equals_full_and_static_frame_is_empty(){
 let case="partial_damage"; let mut h=host(case,256,192);let mut a=Patch{x:70.,bright:false};
 step(&mut h,&mut a);let before=h.pixels();
 pixel_near(pixel(&before,256,75,45),[255,0,0,255],1,case);
 a.x=78.;a.bright=true;step(&mut h,&mut a);let partial=h.pixels();let n=h.info.gpu.redrawn_px;
 assert!(n>0 && h.last_frame_partial(),"{case}: expected partial damage, redrawn_px={n}");
 assert!(partial!=before,"{case}: no visible patch change");
 pixel_near(pixel(&partial,256,72,45),[0,0,0,255],1,case);
 pixel_near(pixel(&partial,256,85,45),[255,255,255,255],1,case);
 h.set_full_redraw(true);step(&mut h,&mut a);same(&partial,&h.pixels(),0,case);
 h.set_full_redraw(false);step(&mut h,&mut a);
 assert_eq!(h.info.gpu.redrawn_px,0,"{case}: unchanged frame damaged");same(&partial,&h.pixels(),0,case);
 println!("QA_RENDER_PASS {case} redrawn_px={n}");
}
struct Picture(Option<ImageId>);
impl App for Picture{fn update(&mut self,c:&mut Context,_:&FrameInfo){if let Some(id)=self.0{c.background().image(rect(10.,10.,60.,60.),0.,id,uv(),Color::WHITE);}}}
#[test]
fn seeded_rgba_allocations_replacements_and_stale_ids(){
 let case="rgba_alloc_replace";let mut h=host(case,96,80);let mut a=Picture(None);step(&mut h,&mut a);let blank=h.pixels();
 let mut r=Lcg(0x5141_2026);let dims=[(1,1),(1,65),(65,1),(3,5),(31,32),(32,33),(33,65)];
 for i in 0..24usize{
  let (w,hh)=if i<dims.len(){dims[i]}else{(1+r.next()%65,1+r.next()%65)};
  let c=[(32+r.next()%224) as u8,(32+r.next()%224) as u8,(32+r.next()%224) as u8,255];
  let id=h.ctx.add_image(w,hh,rgba(w,hh,c));a.0=Some(id);step(&mut h,&mut a);let drawn=h.pixels();
  pixel_near(pixel(&drawn,96,40,40),c,2,case);assert!(drawn!=blank,"{case} i={i} empty despite image");
  h.ctx.remove_image(id);
  step(&mut h,&mut a);same(&blank,&h.pixels(),0,case);
  let burst=h.ctx.add_image(1,1,vec![255,255,255,255]);h.ctx.remove_image(burst);a.0=Some(burst);
  step(&mut h,&mut a);same(&blank,&h.pixels(),0,case);
 }
 println!("QA_RENDER_PASS {case} seed=51412026 cycles=24");
}
struct Assets { ids:Option<(ImageId,ImageId)>, wakes:u32, sleeps:u32 }
impl Assets{fn load(&mut self,c:&mut Context){self.ids=Some((c.add_image(7,3,rgba(7,3,[240,30,50,255])),c.add_image(1,17,rgba(1,17,[20,200,250,255]))));}}
impl App for Assets{
 fn sleep(&mut self,_:&mut Context){self.ids=None;self.sleeps+=1;}
 fn awake(&mut self,c:&mut Context){self.wakes+=1;self.load(c);}
 fn update(&mut self,c:&mut Context,_:&FrameInfo){let mut p=c.background();if let Some((a,b))=self.ids{p.image(rect(8.,8.,40.,36.),7.,a,uv(),Color::WHITE);p.image(rect(54.,18.,61.,44.),0.,b,uv(),Color::WHITE);}}
}
#[test]
fn texture_surfaces_reload_repeatedly_after_sleep(){
 let case="sleep_resource_reload";let mut h=host(case,128,96);let mut a=Assets{ids:None,wakes:0,sleeps:0};a.load(&mut h.ctx);step(&mut h,&mut a);let want=h.pixels();
 pixel_near(pixel(&want,128,25,25),[240,30,50,255],2,case);pixel_near(pixel(&want,128,80,40),[20,200,250,255],2,case);
 for i in 1..=6{let discarded=h.ctx.add_image(3,3,rgba(3,3,[255,255,0,255]));h.ctx.remove_image(discarded);h.sleep(&mut a);step(&mut h,&mut a);assert_eq!((a.sleeps,a.wakes),(i,i));same(&want,&h.pixels(),0,case);}
 println!("QA_RENDER_PASS {case} cycles=6");
}
struct Masks;
impl App for Masks {fn update(&mut self,c:&mut Context,_:&FrameInfo){let mut p=c.background();let outer=p.add_mask(rect(8.,8.,64.,64.),12.,false,Feather::default());p.with_mask(outer,|p|{
 let inner=p.add_mask(rect(8.,8.,48.,48.),0.,false,Feather::default());p.with_mask(inner,|p|{p.clip=rect(0.,0.,48.,80.);p.fill(rect(-20.,-20.,128.,128.),0.,Color::WHITE);});
});}}
#[test]
fn nested_rounded_mask_and_clip_are_independent(){
 let case="nested_masks";let mut h=host(case,80,80);let mut a=Masks;step(&mut h,&mut a);let p=h.pixels();
 pixel_near(pixel(&p,80,32,32),[255;4],2,"positive intersection");
 for (x,y,why) in [(52,32,"clip only"),(32,60,"inner mask only"),(9,9,"rounded outer corner"),(2,32,"outside")] {pixel_near(pixel(&p,80,x,y),[0,0,0,255],2,why);}
 h.set_full_redraw(true);step(&mut h,&mut a);same(&p,&h.pixels(),0,case);
 println!("QA_RENDER_PASS {case}");
}
struct Glasses { on:bool, alt:bool }
impl App for Glasses {fn update(&mut self,c:&mut Context,_:&FrameInfo){let area=c.screen.expand(64.);let mut p=c.background();p.fill(area,0.,Color::hex(0x182040));p.fill(rect(70.,48.,92.,80.),0.,if self.alt{Color::hex(0x00ff00)}else{Color::hex(0xff0000)});
 if self.on {p.glass(&Glass::new(rect(48.,32.,116.,86.),14.,Material::THICK));p.glass(&Glass::new(rect(90.,58.,88.,80.),12.,Material::CLEAR));}
}}
#[test]
fn glass_damage_and_removed_recreated_backdrops_equal_full(){
 let case="glass_backdrops";let mut h=host(case,256,192);let mut a=Glasses{on:true,alt:false};step(&mut h,&mut a);let before=h.pixels();assert!(h.info.gpu.glasses>=2,"{case}: no glass passes");
 a.alt=true;step(&mut h,&mut a);let changed=h.pixels();assert!(before!=changed,"{case}: changed backdrop not visible");
 h.set_full_redraw(true);step(&mut h,&mut a);same(&changed,&h.pixels(),2,case);h.set_full_redraw(false);
 for i in 0..4{a.on=false;step(&mut h,&mut a);assert_eq!(h.info.gpu.glasses,0);assert!(h.pixels()!=changed,"{case}: glass still visible i={i}");a.on=true;step(&mut h,&mut a);assert!(h.info.gpu.glasses>=2);same(&changed,&h.pixels(),2,case);}
 println!("QA_RENDER_PASS {case} cycles=4");
}
struct Fill(bool);
impl App for Fill{fn update(&mut self,c:&mut Context,_:&FrameInfo){let a=c.screen.expand(64.);c.background().fill(a,0.,if self.0{Color::WHITE}else{Color::BLACK});}}
#[test]
fn odd_and_narrow_targets_have_correct_rgba_extent(){
 let case="narrow_targets";let mut r=Lcg(0xdec0_2026);let mut sizes=vec![(1,1),(1,65),(65,1),(17,31),(33,65),(127,73)];for _ in 0..3{sizes.push((1+r.next()%95,1+r.next()%95));}
 for (w,hh) in sizes{let mut h=host(case,w,hh);let mut a=Fill(true);step(&mut h,&mut a);let p=h.pixels();assert_eq!(p.len(),(w*hh*4) as usize);assert!(p.chunks_exact(4).all(|px|px==[255,255,255,255]),"{case}: white {w}x{hh}");a.0=false;step(&mut h,&mut a);let p=h.pixels();assert!(p.chunks_exact(4).all(|px|px==[0,0,0,255]),"{case}: black {w}x{hh}");}
 println!("QA_RENDER_PASS {case} seed=dec02026 sizes=9");
}

struct PixelGrid{ id:ImageId, w:u32,h:u32 }
impl App for PixelGrid{fn update(&mut self,c:&mut Context,_:&FrameInfo){c.background().image(rect(8.,8.,self.w as f32,self.h as f32),0.,self.id,uv(),Color::WHITE);}}
#[test]
fn seeded_nonuniform_texture_texel_centers(){
 let case="seeded_nonuniform_rgba";let mut h=host(case,96,80);let mut r=Lcg(0xa5c32026);
 let mut count=0usize;let mut sizes=vec![(3,5),(5,7),(17,19),(31,33),(63,65)];for _ in 0..4{sizes.push((3+r.next()%63,3+r.next()%63));}
 for (w,hh) in sizes {let mut data=Vec::with_capacity((4*w*hh)as usize);for _ in 0..w*hh {let n=r.next();data.extend_from_slice(&[(n>>24)as u8,(n>>16)as u8,(n>>8)as u8,255]);}
  let id=h.ctx.add_image(w,hh,data.clone());let mut a=PixelGrid{id,w,h:hh};step(&mut h,&mut a);let pic=h.pixels();
  for y in 1..hh-1{for x in 1..w-1{pixel_near(pixel(&pic,96,x+8,y+8),pixel(&data,w,x,y),2,case);count+=1;}}
  h.ctx.remove_image(id);step(&mut h,&mut a);pixel_near(pixel(&h.pixels(),96,9,9),[0,0,0,255],2,"removed random image");
 }
 println!("QA_RENDER_PASS {case} seed=a5c32026 texel_comparisons={count}");
}
