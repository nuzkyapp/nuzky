## A how-to shown in 3D

An example for the motion-graphics and graphics-3d topics. When graphics are asked for: three steps above hands at work on a vertical video, in one scene: a cut through what the hands do, one cue and one change a step. The footage under it, its keyframes cleared, has `transform` `y` 0.21 and a `scale` that fills the lower 58 % and cuts only edges nobody needs. Keep words in the safe area; no finding checks it in 3D.

```json
{"name":"Steps","inputs":{"step 1":"s1","step 2":"s2","step 3":"s3"},"three":{"view":[0,0,1,0.42],"background":"#E0A07A","floor":{"at":-2.4,"color":"#7C6A4E","roughness":0.8},
 "camera":{"position":["0.5*sin(t*0.5)",2.2,"18.7-1.2*inOut(0,end)"],"target":[0,0.6,0]},
 "lights":[{"type":"directional","position":[-5,7,7],"color":"#FFEBD6","soft":1.5},{"type":"directional","position":[6,1,-3],"color":"#9DB8FF","intensity":0.9}],
 "objects":[
  {"type":"group","scale":1.35,"position":[-2.6,0,0],"rotation":[0,"-28+4*sin(t*0.8)",0],"children":[
   {"type":"box","count":2,"size":[3.4,0.8,1.6],"radius":0.06,"position":[0,"-0.5-i*0.84+(i<1?0.5*(1-inOut(press,0.5)):0)",-0.1],"color":"#B98252","vary":0.3,"roughness":0.8,"grain":0.5,"grainSize":0.12},
   {"type":"cylinder","if":"t>drill","radius":0.12,"height":3,"position":[0,"7-6.2*inOut(drill,0.8)+6.2*inOut(drive-1.2,0.6)",0.72],"color":"#8FA0B5","metalness":1,"roughness":0.25},
   {"type":"group","if":"t>drive-0.6","position":[0,"7-5.1*inOut(drive-0.6,0.6)-1.75*inOut(drive,1.5)",0.72],"rotation":[0,"-1440*inOut(drive,1.5)",0],"children":[
    {"type":"cylinder","radius":0.42,"height":0.2,"bevel":0.05,"color":"#D9C08A","metalness":1,"roughness":0.25},
    {"type":"cone","radius":0.2,"height":1.7,"position":[0,-0.9,0],"rotation":[180,0,0],"color":"#D9C08A","metalness":1,"roughness":0.3},
    {"type":"torus","count":8,"radius":"0.21-i*0.018","tube":0.035,"position":[0,"-0.25-i*0.17",0],"rotation":[82,0,0],"color":"#F0DCB0","metalness":1,"roughness":0.2}]}]},
  {"type":"sphere","radius":1.3,"position":[4.2,1.2,-9],"color":"#FFD9A8","emissive":0.9},
  {"type":"box","count":15,"size":[0.95,"2.6+rnd(1)*0.5",0.15],"radius":0.05,"stand":true,"position":["-9+i*1.3",-2.4,"-5+rnd(2)*0.1"],"rotation":[0,0,"rnd(3)*4-2"],"color":"#5A4A55","vary":0.25},
  {"type":"cone","count":7,"radius":0.13,"height":0.9,"position":["0.6+i*0.55+rnd(1)*0.2",-2.27,"0.6+rnd(2)*1.6"],"rotation":[0,"rnd(3)*360",90],"color":"#D9C08A","metalness":1,"roughness":0.3},
  {"type":"text","id":"s1","text":"1 Press","font":"Montserrat","weight":800,"width":3.2,"depth":0.2,"position":[2.2,-0.4,0.4],"scale":"out(press,0.3)*(1-in(drill-0.3,0.2))","color":"#F6EFE3","sideColor":"#6E5530"},
  {"type":"text","id":"s2","text":"2 Drill","font":"Montserrat","weight":800,"width":3.2,"depth":0.2,"position":[2.2,-0.4,0.4],"scale":"out(drill,0.3)*(1-in(drive-0.3,0.2))","color":"#F6EFE3","sideColor":"#6E5530"},
  {"type":"text","id":"s3","text":"3 Drive","font":"Montserrat","weight":800,"width":3.2,"depth":0.2,"position":[2.2,-0.4,0.4],"scale":"out(drive,0.3)","color":"#F6EFE3","sideColor":"#6E5530"}]}}
```

with `cues` `press`, `drill` and `drive`, each on the word that names its step: no step's words or result show before it is said. Build your own thing and place, never the screw or the fence.
