const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const vm=require('node:vm');
const source=fs.readFileSync('static/app.js','utf8');
function render(data){
 const context=vm.createContext({data});
 vm.runInContext("function esc(s){return String(s??'').replace(/[&<>\"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','\"':'&quot;',\"'\":'&#39;'}[c]))}",context);
 vm.runInContext(source.slice(source.indexOf('function clinicalPrintRecord('),source.indexOf('let clinicalPrintView=')),context);
 return vm.runInContext('clinicalPrintDocument(data)',context);
}
test('clinical print escapes patient, filters and multiline records while preserving status',()=>{
 const html=render({patient:{id:1,name:'<img src=x onerror=alert(1)>',dob:''},generated_at:'today',filters:{q:'<script>bad</script>'},total:1,events:[{id:2,kind:'procedures',date:'2026-10-13',recorded_at:'now',record:{description:'First line\n<script>bad</script>',status:'planned',fee_cents:99999}}]});
 assert.ok(!html.includes('<script>'));assert.ok(!html.includes('<img'));
 assert.match(html,/&lt;script&gt;/);assert.match(html,/First line\n/);assert.match(html,/planned/);assert.ok(!html.includes('99999'));
});
test('periodontal print distinguishes missing, zero, false and unrecorded measurements',()=>{
 const html=render({patient:{id:1,name:'Fixture'},generated_at:'now',filters:{},total:1,events:[{id:3,kind:'perio_exams',date:'today',record:{status:'draft',teeth:[{tooth:'1',missing:true},{tooth:'2',missing:false,mobility:0,furcation:null,sites:[{site:'MB',probing_depth_mm:0,gingival_margin_mm:-2,bleeding:false,suppuration:null,mgj_mm:0,furcation_grade:3}]}]}}]});
 assert.match(html,/MGJ \(mm\)/);assert.match(html,/<td>0<\/td><td>3<\/td><\/tr>/);assert.match(html,/Tooth 1 · Missing/);assert.match(html,/Mobility: 0/);assert.match(html,/draft/);assert.match(html,/<td>0<\/td><td>-2<\/td><td>No<\/td><td>Not recorded/);
});
