const {test}=require('node:test');
const assert=require('node:assert/strict');
const vm=require('node:vm');
const fs=require('node:fs');
const source=fs.readFileSync('static/app.js','utf8');
function chart(records={}){
 const ctx=vm.createContext({related:k=>records[k]||[],esc:s=>String(s??''),btn:()=>'',badge:()=>''});
 const start=source.indexOf('const permanentTeeth='),end=source.indexOf('views.Chart=function()',start);
 vm.runInContext(source.slice(start,end),ctx);
 return expression=>vm.runInContext(expression,ctx);
}
test('mixed chart retains every identity despite missing primary or planned successor',()=>{
 const run=chart({tooth_findings:[{id:1,tooth:'A',finding:'missing'},{id:2,tooth:'4',finding:'caries',surfaces:'O'}],procedures:[{tooth:'5',status:'planned'}]});
 assert.equal(run("shownTeeth('mixed').length"),52);
 assert.equal(run("new Set(shownTeeth('mixed')).size"),52);
 assert.equal(run("shownTeeth('mixed').includes('A')&&shownTeeth('mixed').includes('4')"),true);
 for(const view of ['mouthChart','rowsChart']){
  const html=run(`chartDentition='mixed';${view}()`);
  assert.match(html,/data-chart-tooth="A"/);
  assert.match(html,/data-chart-tooth="4"/);
  assert.match(html,/surface caries/);
  const ids=[...html.matchAll(/id="([^"]+)"/g)].map(m=>m[1]);
  assert.equal(new Set(ids).size,ids.length,'clip paths must be unique');
  assert.equal((html.match(/tabindex="0"/g)||[]).length,1);
 }
});
test('default dentition uses recorded identities and not age',()=>{
 assert.equal(chart()("defaultDentition({dob:'2020-01-01'})"),'permanent');
 assert.equal(chart({procedures:[{tooth:'T',status:'planned'}]})("defaultDentition()"),'mixed');
});
test('succession mapping round trips and rendered modes have correct counts',()=>{
 const run=chart();
 assert.equal(run("primaryTeeth.every(t=>predecessorOf(successorOf(t))===t)"),true);
 for(const [mode,count] of [['primary',20],['permanent',32],['mixed',52]]){
  for(const view of ['mouthChart','rowsChart'])assert.equal((run(`chartDentition='${mode}';${view}()`).match(/data-chart-tooth=/g)||[]).length,count);
 }
});
test('procedure overlays retain status, aggregate surfaces, and filter without hiding findings',()=>{
 const records={tooth_findings:[{id:1,tooth:'4',finding:'caries',surfaces:'O'}],procedures:[
  {tooth:'4',status:'planned',surfaces:'MMO',code:'P'},
  {tooth:'4',status:'accepted',surfaces:'D',code:'A'},
  {tooth:'4',status:'completed',surfaces:'O',code:'C'},
  {tooth:'4',status:'existing',surfaces:'B',code:'E'},
  {tooth:'4',status:'referred',surfaces:'L',code:'R'},
  {tooth:'4',status:'invalid',surfaces:'F',code:'X'}]};
 const before=JSON.stringify(records),run=chart(records);
 for(const view of ['mouthChart','rowsChart']){
  const html=run(`chartDentition='mixed';${view}()`);
  for(const layer of ['planned','completed','existing','referred'])assert.ok(html.includes(`data-procedure-layer="${layer}"`));
  assert.ok(!html.includes('data-procedure-layer="invalid"'));
  assert.match(html,/surface caries/);
 }
 const overlays=run("procedureSurfaces(toothRecord('4'),l=>'<path/>','fixture')");
 assert.equal((overlays.match(/data-procedure-layer="planned"/g)||[]).length,3);
 run("chartProcedureLayers.delete('planned')");
 const hidden=run('mouthChart()');
 assert.ok(!hidden.includes('data-procedure-layer="planned"'));
 assert.match(hidden,/data-procedure-layer="completed"/);
 assert.match(hidden,/surface caries/);
 assert.match(run("toothSummary(toothInfo('4'),toothRecord('4'))"),/accepted procedure A surfaces D/);
 assert.equal(JSON.stringify(records),before);
});
test('missing teeth suppress surface overlays while preserving procedure text; unsurfaced procedures do not invent geometry',()=>{
 const run=chart({tooth_findings:[{id:1,tooth:'A',finding:'missing'}],procedures:[{tooth:'A',status:'planned',surfaces:'M',code:'P'},{tooth:'4',status:'planned',surfaces:'',code:'Q'}]});
 assert.equal(run("procedureSurfaces(toothRecord('A'),l=>'<path/>','fixture')"),'');
 assert.equal(run("procedureSurfaces(toothRecord('4'),l=>'<path/>','fixture')"),'');
 assert.match(run("toothSummary(toothInfo('A'),toothRecord('A'))"),/planned procedure P surfaces M/);
});
test('pose projection preserves identity and separates depth axes without changing records',()=>{
 const run=chart({tooth_positions:[{tooth:'4',revision:1,position:{shift_m:2,shift_o:3,shift_b:4}},{tooth:'4',revision:2,position:{shift_m:5,shift_o:6,shift_b:7}}]});
 assert.equal(run("toothPosition('4').revision"),2);
 assert.equal(run('JSON.stringify(projectPose())'),'[1,0,0,1,0,0]');
 assert.equal(run("JSON.stringify(projectPose({shift_m:2,shift_o:3,shift_b:4},'occlusal'))"),'[1,0,0,1,2,4]');
 assert.equal(run("JSON.stringify(projectPose({shift_m:2,shift_o:3,shift_b:4},'facial'))"),'[1,0,0,1,2,3]');
 assert.equal(run("positionTransform('4','occlusal',{sx:1,sy:-1})"),'matrix(1.00 0.00 0.00 1.00 10.00 -14.00)');
 assert.equal(run("positionTransform('4','occlusal',{sx:-1,sy:-1})"),'matrix(1.00 0.00 0.00 1.00 -10.00 -14.00)');
 assert.ok(Math.abs(run("projectPose({rotate:90},'occlusal')[0]"))<1e-10);
 assert.equal(run("projectPose({rotate:90},'occlusal')[1]"),-1);
 assert.equal(run("projectPose({tip_m:90},'facial')[1]"),1);
});
test('hidden anatomy retains selectable identity and clinical description in every layout',()=>{
 const run=chart({tooth_visibility:[{tooth:'4',revision:1,hidden:false},{tooth:'4',revision:2,hidden:true}],tooth_findings:[{id:1,tooth:'4',finding:'caries',surfaces:'O'}]});
 for(const view of ['mouthChart','rowsChart']){
  const html=run(`${view}()`);
  const g=html.match(/<g class="chart-tooth display-hidden[^]*?data-chart-tooth="4"[^]*?<\/g>/)?.[0];
  assert.ok(g,'hidden tooth retains its button');
  assert.match(g,/Anatomy hidden from display/);
  assert.match(g,/caries O/);
  assert.ok(!g.includes('positioned-anatomy'));
  assert.match(g,/tooth-label/);
 }
 assert.match(run('hiddenToothSummary()'),/tooth-select:4/);
});
