const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const vm=require('node:vm');
test('read-only staff can review, print, export and enlarge clinical views without mutation controls',()=>{
 const source=fs.readFileSync('static/app.js','utf8');
 const actions=['clinical-print-review','clinical-print-back','clinical-print-now','annotation-export','chart-enlarge','visit-history-view','visit-history-open:1','annotation-save','annotation-place-label','finding','procedure'];
 const buttons=actions.map(action=>({dataset:{action},hidden:false}));
 const context=vm.createContext({document:{querySelectorAll:selector=>selector==='[data-action]'?buttons:[]}});
 vm.runInContext(source.slice(source.indexOf('function applyRoleControls('),source.indexOf('const roleChartBase=')),context);
 vm.runInContext("applyRoleControls('read_only')",context);
 for(const button of buttons)assert.equal(button.hidden,['annotation-save','annotation-place-label','finding','procedure'].includes(button.dataset.action),button.dataset.action);
});
