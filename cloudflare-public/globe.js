(() => {
  let canvas=document.querySelector('#earth'), ctx, renderGPU;
  if(typeof landCoordinates==='undefined')return;
  const orbit=document.querySelector('#orbit'), hero=canvas.parentElement;
  const rad=Math.PI/180, points=new Float32Array(landCoordinates.length/2*3);
  for(let i=0;i<landCoordinates.length;i+=2){
    const lon=landCoordinates[i]*rad/100,lat=landCoordinates[i+1]*rad/100;
    const j=i/2*3;
    points[j]=Math.cos(lat)*Math.sin(lon);
    points[j+1]=Math.sin(lat);
    points[j+2]=Math.cos(lat)*Math.cos(lon);
  }
  // Sample illustrative routes in the land dots' coordinate system.
  const routes = [
    [-74,41,0,52], [-122,38,-99,19], [2,49,31,30], [-46,-24,-74,4],
    [104,1,139,36], [151,-34,174,-37], [73,19,55,25], [18,-34,37,-1],
    [127,38,-123,49], [-79,44,-22,64], [-3,40,-43,-23], [121,31,101,14]
  ].map(([lon,lat,toLon,toLat]) => {
    function surface(a,b) {
      return [Math.cos(b*rad)*Math.sin(a*rad),Math.sin(b*rad),Math.cos(b*rad)*Math.cos(a*rad)];
    }
    const start=surface(lon,lat), end=surface(toLon,toLat);
    const angle=Math.acos(start.reduce((sum,v,j)=>sum+v*end[j],0));
    return Array.from({length:81}, (_,i)=>{
      const t=i/80, lift=(1+0.14*Math.sin(Math.PI*t))/Math.sin(angle);
      return start.map((v,j)=>lift*(Math.sin((1-t)*angle)*v+Math.sin(t*angle)*end[j]));
    });
  });
  try { renderGPU=createGlobeRenderer(canvas,points,routes); } catch(error){console.warn('Globe graphics fallback',error)}
  function useCanvasFallback(){
    const replacement=canvas.cloneNode(false);
    canvas.replaceWith(replacement);canvas=replacement;
    renderGPU=null;ctx=canvas.getContext('2d');
  }
  if(!renderGPU)useCanvasFallback();
  else canvas.addEventListener('webglcontextlost',()=>{useCanvasFallback();measureLayout()},{once:true});
  let connectionTime=0;
  let yaw=30*rad,pitch=16*rad,frame=0;
  let wavePhase = 0, actionBottom = 0;
  let tracks;
  const halo=document.createElement('canvas'), glow=halo.getContext('2d');
  const sphere=document.createElement('canvas');
  let sphereKey='';
  const land=document.createElement('canvas');
  const landCtx=land.getContext('2d');
  let dotsImage, dotStamps, landPixels, cachedDotRadius;
  function prepareLand(size, radius) {
    land.width=land.height=size;
    dotsImage=landCtx.createImageData(size,size);
    landPixels=new Uint32Array(dotsImage.data.buffer);
    cachedDotRadius=radius;
    // Cache subpixel coverage so fine dots glide without snapping to pixels.
    const reach=Math.ceil(radius+1), stamps=[];
    for(let fy=0;fy<8;fy++)for(let fx=0;fx<8;fx++){
      const offsets=[],values=[];
      for(let y=-reach;y<=reach;y++)for(let x=-reach;x<=reach;x++){
        const coverage=Math.min(1, radius+.5-Math.hypot(x+.5-(fx+.5)/8,y+.5-(fy+.5)/8));
        if(coverage<=0)continue;
        offsets.push(y*size+x);
        values.push((Math.round(coverage*255)*0x1000000+0xffffff)>>>0);
      }
      stamps.push({offsets,values});
    }
    dotStamps=stamps;
  }
  const colors=['#02eff1','#42f518','#ffca09','#ff2446'];
  const palette=colors.map(hex=>{
    const pulse=document.createElement('canvas');
    pulse.width=pulse.height=48;
    const context=pulse.getContext('2d');
    const glow=context.createRadialGradient(24,24,0,24,24,24);
    glow.addColorStop(0,'#fff');
    glow.addColorStop(.14,hex);
    glow.addColorStop(.42,hex+'ef');
    glow.addColorStop(1,hex+'00');
    context.fillStyle=glow;
    context.fillRect(0,0,48,48);
    return {hex,pulse,rgb:[1,3,5].map(i=>parseInt(hex.slice(i,i+2),16)/255)};
  });
  const flights=routes.map(()=>({cycle:-1,color:null}));
  function updateFlightColors(time){
    flights.forEach((flight,i)=>{
      const cycle=Math.floor(time/4800+i*.382);
      if(cycle!==flight.cycle){
        flight.cycle=cycle;
        flight.color=palette[Math.floor(Math.random()*palette.length)];
      }
    });
  }
  function measureLayout(){
    tracks = null;
    actionBottom = hero.querySelector(".hero-actions").getBoundingClientRect().bottom - canvas.getBoundingClientRect().top;
    update();
  }
  let nextFrame=0;
  function draw(now){
    frame=0;
    if (visible && !document.hidden && !motion.matches) {
      // Reserve GPU time between frames on high-refresh displays.
      // Keep the deadline on a fixed clock so early callbacks never accumulate drift.
      const period=1000/60;
      if(previousTick && now+.6<nextFrame){update();return}
      if(!previousTick || now-nextFrame>=period)nextFrame=now;
      nextFrame+=period;
      const elapsed = previousTick ? Math.min(now - previousTick, 150) : 0;
      previousTick = now;
      connectionTime += elapsed;
      if (!touches.size) yaw += elapsed * 2 * Math.PI / 120000;
      wavePhase += elapsed * 2 * Math.PI / 8500;
      update();
    }
    const w=canvas.clientWidth,h=canvas.clientHeight,dpr=Math.min(devicePixelRatio,2);
    if(!w||!h)return;
    if(canvas.width!==Math.round(w*dpr)||canvas.height!==Math.round(h*dpr)){
      canvas.width=Math.round(w*dpr);canvas.height=Math.round(h*dpr);
    }

    const mobile=w<=760,cx=w*(mobile?.53:.708),cy=h*(mobile?.58:.51);
    const base=mobile?Math.min(w*.42,h*.29):Math.min(w*.245,h*.44),r=base;
    const amplitude = motion.matches ? 0 : r * .055;
    const lift = Math.max(mobile ? 0 : r * .15, actionBottom + 44 + amplitude - (cy - r * .20));
    updateFlightColors(connectionTime);
    // Measure distance on one guide so all four lanes carry the same crest.
    function sampleCurve(control, steps) {
      return Array.from({length:steps+1}, (_,i)=>{
        const t=i/steps, u=1-t;
        const weights=[u*u*u,3*u*u*t,3*u*t*t,t*t*t];
        return [0,1].map(axis=>control.reduce((sum,p,j)=>sum+weights[j]*p[axis],0));
      });
    }
    function makeTrack(index) {
      const y=cy+r*(-.06+index*.17), x=cx+r*(1.065+index*.008);
      const tip=cy+r*(-.34+index*.12);
      function edges(lower) {
        const width=lower?r*.07:0, limb=x+(lower?1:-1)*r*.008;
        return [
          sampleCurve([[-20,y-r*.125+lift+width],[cx*.62,y+r*.30+lift+width],
            [limb,y+r*.27+width],[limb,tip]],160),
          sampleCurve([[limb,tip],[limb,tip-r*(lower?.16:.14)],
            [cx+r*.87,tip-r*(lower?.27:.25)],[cx+r*.55,tip-r*(lower?.285:.27)]],64)
        ];
      }
      return {upper:edges(false),lower:edges(true),x};
    }
    if(!tracks){
      const lanes=colors.map((_,i)=>makeTrack(i));
      let length=0, previous=lanes[0].upper[0][0];
      const phases=lanes[0].upper.map(points=>points.map(([x,y])=>{
        length+=Math.hypot(x-previous[0],y-previous[1]);previous=[x,y];
        return length*2*Math.PI/(w*.82);
      }));
      tracks={lanes,phases};
    }
    if(renderGPU){
      renderGPU({w,h,cx,cy,r,dpr,yaw,pitch,tracks,phase:wavePhase,amplitude,time:connectionTime,flights,connections:!motion.matches});
      hero.classList.add('earth-ready');return;
    }
    if(!ctx)return;
    ctx.setTransform(dpr,0,0,dpr,0,0);ctx.clearRect(0,0,w,h);
    const wave=tracks.phases.map(phase=>phase.map(v=>amplitude*Math.sin(wavePhase-v)));
    const glowScale=0.25;
    if(halo.width!==Math.ceil(w*glowScale)||halo.height!==Math.ceil(h*glowScale)){
      halo.width=Math.ceil(w*glowScale);halo.height=Math.ceil(h*glowScale);
    }
    function ribbons(rear){
      glow.setTransform(glowScale,0,0,glowScale,0,0);
      glow.clearRect(0,0,halo.width/glowScale,halo.height/glowScale);
      const paint=colors.map((_,i)=>ribbon(i,rear));
      ctx.drawImage(halo,0,0,halo.width/glowScale,halo.height/glowScale);
      paint.forEach(drawBand=>drawBand());
    }
    function ribbon(index,rear){
      const section=rear?1:0;
      const lane=tracks.lanes[index], tipX=lane.x;
      const top=lane.upper[section], bottom=lane.lower[section], offset=wave[section];
      const upper=new Path2D();
      // Extend the rear cap underneath the opaque front mesh by two CSS pixels.
      // Adjacent antialiased caps otherwise leave a hairline at the turnaround.
      if(rear){
        upper.moveTo(top[0][0],top[0][1]+offset[0]+2);
        upper.lineTo(top[0][0],top[0][1]+offset[0]);
      } else upper.moveTo(top[0][0],top[0][1]+offset[0]);
      for(let i=1;i<top.length;i++) upper.lineTo(top[i][0],top[i][1]+offset[i]);
      const band=new Path2D(upper);
      for(let i=bottom.length-1;i>=0;i--) band.lineTo(bottom[i][0],bottom[i][1]+offset[i]);
      if(rear)band.lineTo(bottom[0][0],bottom[0][1]+offset[0]+2);
      band.closePath();
      const colour=colors[index];
      const light=ctx.createLinearGradient(cx+r*.80,0,tipX,0);
      light.addColorStop(0,colour+(rear?'28':'ff'));
      light.addColorStop(.7,colour+(rear?'70':'ff'));
      light.addColorStop(1,colour);
      glow.fillStyle=light;
      glow.shadowColor=colour;
      glow.shadowBlur=Math.max(2,r*.075*glowScale);
      // Only composite the soft shadow. An enlarged copy of the low-resolution
      // solid band produces a second, stair-stepped edge beside the sharp band.
      glow.save();
      const shift=halo.width+64;
      glow.translate(-shift/glowScale,0);
      glow.shadowOffsetX=shift;
      glow.fill(band);
      glow.restore();
      return () => {
        ctx.fillStyle=light;ctx.fill(band);
        ctx.strokeStyle=rear?colour+'80':'#ffffffaa';
        ctx.lineWidth=Math.max(.65,r*.0028);ctx.stroke(upper);
      };
    }
    ribbons(true);
    const center=r+24;
    const key=r+','+dpr;
    if(sphereKey!==key){
      sphereKey=key;
      sphere.width=sphere.height=Math.ceil(center*2*dpr);
      const baseCtx=sphere.getContext('2d');
      baseCtx.scale(dpr,dpr);
    const shade=baseCtx.createRadialGradient(center-r*.18,center-r*.35,r*.02,center,center,r);
    shade.addColorStop(0,'#1d1d1d');shade.addColorStop(.88,'#060606');shade.addColorStop(1,'#3b3b3b');
    baseCtx.beginPath();baseCtx.arc(center,center,r,0,2*Math.PI);baseCtx.fillStyle=shade;baseCtx.shadowColor='#cccccc';baseCtx.shadowBlur=18;baseCtx.fill();baseCtx.shadowBlur=0;
    baseCtx.lineWidth=1.6;baseCtx.strokeStyle='#ffffff';baseCtx.stroke();
    }
    ctx.drawImage(sphere,cx-center,cy-center,sphere.width/dpr,sphere.height/dpr);
    const sy=Math.sin(yaw),co=Math.cos(yaw),sp=Math.sin(pitch),cp=Math.cos(pitch);
    const dotRadius=Math.max(.5,r*.0029)*dpr;
    const pad=Math.ceil(dotRadius)+2, landSize=2*(Math.ceil(r*dpr)+pad);
    if(!dotsImage || land.width!==landSize || cachedDotRadius!==dotRadius) {
      prepareLand(landSize,dotRadius);
    }
    landPixels.fill(0);
    const half=landSize/2, scale=r*dpr;
    for(let i=0;i<points.length;i+=3){
      const x=points[i], y=points[i+1], z=points[i+2], depth=z*co-x*sy;
      if(depth*cp+y*sp<=0)continue;
      const px=half+scale*(x*co+z*sy), py=half-scale*(y*cp-depth*sp);
      const ix=Math.floor(px), iy=Math.floor(py);
      const stampIndex=Math.floor((py-iy)*8)*8+Math.floor((px-ix)*8);
      const stamp=dotStamps[stampIndex], base=iy*landSize+ix;
      for(let j=0;j<stamp.offsets.length;j++){
        const k=base+stamp.offsets[j];
        landPixels[k]=Math.max(landPixels[k],stamp.values[j]);
      }
    }
    landCtx.putImageData(dotsImage,0,0);
    ctx.drawImage(land,cx-half/dpr,cy-half/dpr,landSize/dpr,landSize/dpr);

    if (!motion.matches) {
      ctx.save();
      ctx.lineCap='round';
      function project([x,y,z]) {
        const u=x*co+z*sy, depth=z*co-x*sy, v=y*cp-depth*sp;
        return {x:cx+r*u,y:cy-r*v,visible:depth*cp+y*sp>=0 || u*u+v*v>1};
      }
      routes.forEach((route,index)=>{
        const phase=(connectionTime/4800+index*0.382)%1;
        if (phase>=0.86) return;
        const head=Math.min(80,phase/0.66*80), first=Math.max(0,Math.floor(head)-44);
        const arrival=Math.max(0,(phase-0.66)/0.20);
        let prev=project(route[first]);
        ctx.strokeStyle=flights[index].color.hex;
        ctx.lineWidth=Math.max(1.5,r*0.004);
        for(let i=first+1;i<=Math.ceil(head);i++) {
          const f=Math.min(1,head-i+1);
          const point=f===1 ? project(route[i]) : project(route[i].map((v,j)=>route[i-1][j]+f*(v-route[i-1][j])));
          if(prev.visible && point.visible) {
            ctx.globalAlpha=Math.sqrt(Math.min(1,1-(head-i)/44))*(1-arrival);
            ctx.beginPath();ctx.moveTo(prev.x,prev.y);ctx.lineTo(point.x,point.y);ctx.stroke();
          }
          prev=point;
        }
        if(prev.visible) {
          ctx.globalAlpha=1-arrival;
          const size=Math.max(1.9,r*.006)*4;
          ctx.drawImage(flights[index].color.pulse,prev.x-size,prev.y-size,size*2,size*2);
          if(arrival>0) {
            ctx.beginPath();ctx.arc(prev.x,prev.y,2+arrival*r*0.025,0,Math.PI*2);ctx.stroke();
          }
        }
      });
      ctx.restore();
    }
    ribbons(false);
    hero.classList.add('earth-ready');
  }
  function update(){if(!frame)frame=requestAnimationFrame(draw)}
  const clamp=(v,min,max)=>Math.max(min,Math.min(max,v));
  function reset(){yaw=30*rad;pitch=16*rad;update()}
  const touches=new Map();
  const motion = matchMedia('(prefers-reduced-motion: reduce)');
  let visible = false;
  let previousTick = 0;
  function scheduleRotation() {
    previousTick = 0;
    if (visible && !document.hidden) update();
  }
  new IntersectionObserver(([entry]) => {
    visible = entry.isIntersecting;
    scheduleRotation();
  }).observe(hero);
  motion.addEventListener('change', () => {measureLayout();scheduleRotation()});
  document.addEventListener('visibilitychange', scheduleRotation);
  orbit.onpointerdown=e=>{orbit.setPointerCapture(e.pointerId);touches.set(e.pointerId,{x:e.clientX,y:e.clientY});scheduleRotation()};
  orbit.onpointermove=e=>{
    const old=touches.get(e.pointerId);if(!old)return;
    touches.set(e.pointerId,{x:e.clientX,y:e.clientY});
    if(touches.size!==1)return;
    {yaw+=(e.clientX-old.x)*.008;pitch=clamp(pitch+(e.clientY-old.y)*.008,-1.5,1.5);update()}
  };
  orbit.onlostpointercapture=orbit.onpointercancel=orbit.onpointerup=e=>{if(touches.delete(e.pointerId))scheduleRotation()};
  orbit.onkeydown=e=>{
    switch(e.key){case 'ArrowLeft':yaw-=.12;break;case 'ArrowRight':yaw+=.12;break;case 'ArrowUp':pitch=clamp(pitch+.12,-1.5,1.5);break;case 'ArrowDown':pitch=clamp(pitch-.12,-1.5,1.5);break;case 'Home':reset();break;default:return}
    e.preventDefault();update();
  };

  const layoutObserver = new ResizeObserver(measureLayout);
  layoutObserver.observe(hero);
  layoutObserver.observe(hero.querySelector(".intro"));
  measureLayout();
})();









