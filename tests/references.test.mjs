import assert from 'node:assert/strict';
import test from 'node:test';
import {readFile} from 'node:fs/promises';
import vm from 'node:vm';

export async function runReferenceTests() {
  const [fields, js] = await Promise.all(['intake.js','references.js'].map(name =>
    readFile(new URL('../static/' + name, import.meta.url), 'utf8')));
  const elements = new Map();
  const editor = {open: true};
  const db = {
    definitions: {d: {name: '开发板'}},
    attributes: {manufacturer: {id: 'manufacturer', kind: 'reference', name: '厂商'},
      oldName: {id: 'oldName', kind: 'text', name: '历史名称'}},
    items: {
      board: {id: 'board', name: '开发板', definition_id: 'd', values: {
        manufacturer: [{value: 'org', role: '板子'}, {value: 'org', role: '芯片'}],
        oldName: [{value: 'org', role: ''}]}},
      org: {id: 'org', name: '厂商记录', definition_id: 'd',
        values: {manufacturer: [{value: 'board', role: '示例'}]}}
    }
  };
  db.definitions.d.fields = Object.values(db.attributes);
  let edited;
  let body = '';
  let apiResult = {cycles: [{path: ['board','org','board'], description:'开发板 → 厂商记录 → 开发板'}]};
  const state = vm.createContext({
    db, all:Object.values, pageData: rows => rows, link: (name,action,id) => `[${action}:${id}]${name}`,
    esc: String, table: (_,rows) => rows.join(''), empty: text => text, textPages: text => [text],
    $: s => s === '#editor' ? editor : elements.get(s),
    dialog: (_,html,actions) => {
      editor.open = true;
      body = html;
      elements.clear();
      for (const [,id] of (html+actions).matchAll(/id="([^"]+)"/g)) elements.set('#'+id, {});
    },
    api: async () => apiResult, render(){}, hide(){editor.open=false},
    editItem(id,options) { edited={id,options}; }, onCancel(){}, detail:null, detailTab:'', page:4
  });
  vm.runInContext(fields,state);
  vm.runInContext(js,state);
  const panel = vm.runInContext("incomingReferencesPanel('org')",state);
  assert.match(panel,/板子/);
  assert.match(panel,/芯片/);
  assert.ok(!panel.includes('历史名称'));
  assert.equal(panel.match(/\[item:board\]/g)?.length,2);
  await vm.runInContext('showReferenceCycles()',state);
  assert.match(body,/第 1 段/);
  elements.get('#rc-next-edge').onclick();
  assert.match(body,/第 2 段/);
  elements.get('#rc-edit').onclick();
  assert.equal(edited.id,'org');
  assert.equal(edited.options.step,'values');
  assert.equal(edited.options.fieldId,'manufacturer');
  assert.equal(editor.open,false);

  apiResult = {cycles:[]};
  await vm.runInContext('showReferenceCycles()',state);
  assert.match(body,/未发现/);
  assert.ok(!elements.has('#rc-edit'));
  return ['按属性类型与角色反查引用来源','从循环路径定位到来源对象和属性','无环时显示检查结果'];
}

test('反查角色与旧环定位', runReferenceTests);
