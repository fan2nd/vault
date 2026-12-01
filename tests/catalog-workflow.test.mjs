import assert from 'node:assert/strict';
import test from 'node:test';
import {readFile} from 'node:fs/promises';
import vm from 'node:vm';

export async function runCatalogWorkflowTests() {
  const context = vm.createContext({window: {innerHeight: 700, addEventListener() {}}});
  const source = await readFile(new URL('../static/catalog.js', import.meta.url), 'utf8');
  vm.runInContext(source, context);
  const values = Array.from({length: 500}, (_, i) => '候选 ' + (i + 1));
  const preview = context.enumImportPreview(['原有'], [...values, 'ACME, Inc.', 'ACME, Inc.', ' 原有 ', ''].join('\r\n'));
  assert.equal(preview.added, 501);
  assert.equal(preview.duplicates, 2);
  assert.deepEqual(Array.from(preview.rows.slice(-3), row => [row.name, row.duplicate]),
    [['ACME, Inc.', false], ['ACME, Inc.', true], ['原有', true]]);
  const list = {page: 0};
  const output = [];
  while (output.length < values.length) {
    output.push(...context.catalogPage(values, list).visible);
    list.page++;
  }
  assert.deepEqual(output, values);
  assert.deepEqual(Array.from(context.catalogPage(['筛选后的尾项'], list).visible), ['筛选后的尾项']);
  assert.equal(list.page, 0);
  return ['批量预览按行保留逗号并分别识别已存在和重复输入', '500 项候选分页及过滤后的页码恢复'];
}

test('批量枚举预览与搜索分页', runCatalogWorkflowTests);
