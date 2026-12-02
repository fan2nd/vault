# 需求跟踪表 TR-001 · 1.0.0

1.0.0 的基线见下表。后文保留分阶段的实施与验收记录。

| 条目 | 实现位置 | 验收依据 |
|---|---|---|
| 产品与磁盘版本 | Cargo.toml、main.rs、mcp.rs、store.rs | 程序及握手显示 1.0.0，同一版本字段区分正式格式 1 和可兼容的旧 schema 6。历史同号且结构不同、未知版本、缺表或数据有误的库，启动均应失败并保留数据。 |
| API-001、API-002 | mcp_tools.rs、mcp_items.rs、mcp_catalog.rs、mcp_organize.rs | 通过 MCP 查询、编辑、按位置设零；归类与批量整理沿用事务校验。 |
| CAT-02 | category_removal.rs、api.rs、catalog.js | 核对所属记录和依赖；迁空后移除或选移到未分类，保留位置、库存和属性值。 |

验收结果详见 [VR-001](verification.md)。

### 2026-11-28 实施基线及后续补充

此表记录最初的需求跟踪，之后的实施状态在各版本记录中更新。

| 需求 | 设计 | 实现 | 验证及状态 |
|---|---|---|---|
| DEP-001 单设备访问 | UX-A / ARC 模块 | src/main.rs | 端口绑定受环境限制，实际访问待验收 |
| DEP-002 Rust 嵌入网页 | ARC 模块 | Cargo.toml、src/api.rs | release 编译通过 |
| DEP-003 同启前后端、不打开浏览器 | ARC 模块 | src/main.rs | 单监听服务；代码检查通过，运行待验收 |
| DEP-004 无杂项脚本 | ARC 模块 | Cargo / Rust 入口 | 旧启动脚本与 Python 缓存已清理；无新增构建/启动脚本 |
| MAT-001 多种物料 | UX-B/C | model/store、static/app.js | 分类及物料实际写入测试通过；UI 待验收 |
| MAT-002 自定义分类字段 | UX-F | model/store、editDefinition | 引用和数字字段测试通过；其他类型交互待验收 |
| MAT-003 规格独立登记 | UX-C | Item UUID | 按独立条目登记；人工验收待完成 |
| MAT-004 多值属性 | UX-F | Cell 数组 | 多引用及多数字查询测试通过 |
| MAT-005 引用角色 | UX-F | Cell.role | 板卡/芯片厂商角色与来源校验通过 |
| EXT-001 厂商可扩展 | UX-F | Definition / Item | 重命名仍保持引用测试通过 |
| EXT-002 任意资料列表 | UX-F | Definition.kind=list | 建列表及跨定义引用测试通过 |
| EXT-003 配置扩展 | UX-F | 字段配置表单及存储 | 已有数据字段变更保护测试通过；UI 待验收 |
| INV-001 精确数量 | UX-D / ARC 数据模型 | u64 数量 | 整数测试通过；小数精度待确认 |
| INV-002 多位置汇总 | UX-D | quantities / total | 多位置、失败原子回滚测试通过 |
| INV-003 直接改数量 | UX-D | PUT /api/quantities | 无出入库单；并发修改一成功一冲突测试通过 |
| INV-004 数量零 | UX-D | quantities | 零值保存、重启读取通过；空输入 UI 待验收 |
| LOC-001 自由层级 | UX-E | Place.parent_id | 多层路径及禁止循环测试通过 |
| LOC-002 盒子也是物料 | UX-E | Item.container | 型号关联及实例派生数量测试通过 |
| LOC-003 独立盒子实例 | UX-E | Place.model_id | 两实例独立 UUID/路径测试通过；计数约定待使用反馈 |
| LOC-004 格位仅位置 | UX-E | model_id 可空 | 无型号格位建档通过 |
| DOC-001 文件关联 | UX-G | 文件页占位 | 未实现；上传或路径模式待确认 |
| DOC-002 不要求全文解析 | UX-G | 未引入全文系统 | 范围遵守；不代表文件功能完成 |
| LAB-001 多层级标签 | UX-H | POST /api/labels | 位置标签及目标类型检查通过；扫描未实现 |
| LAB-002 标签机解耦 | UX-H / ARC 标签 | docs/label-adapters.md | 导出不含设备配置；未接实物打印机 |
| API-001 AI 查询选型 | UX-I | /api/query、/mcp | 多值数值范围与缺失参数测试通过；真实 AI 客户端待联调 |
| API-002 MCP 修改仓储数据 | REQ-001 §2.7、[MCP 写入设计](architecture.md#mcp-写入设计) | MCP、网页和 REST 共用库存与整理业务规则 | 1.0.0 验收覆盖单位置设零、局部属性修改、附件关联、种类及位置维护、公共字段、回收与归类、整理批次冲突回滚，以及跨 MCP 和网页回读。实测范围见 [VR-001](verification.md)。 |
| DHF-001 文档 | DHF 目录 | requirements/architecture/uiux/traceability/verification | 文档已更新 |
| DHF-002 确认后实施 | ARC 实施依据 | 本次指令记录 | 依据“开始实现”；保留未决事项，不冒充全部需求确认 |

变更：v0.2 增加实际实现与测试映射，替换 v0.1 的全部“待实现”占位；未通过人工验收的项目不标记整体完成。

## v0.3 重构与文件补充

下表覆盖上述条目中已经过时的状态；验证依据 VR-001 v0.3（20 项业务测试）。

| 需求 | 实现 | 验证状态 |
|---|---|---|
| MAT-002/004/005、EXT-001/002/003 | model Attribute/Binding/Cell、store 分表、catalog.js | 跨种类共享、多值与角色引用通过 |
| MAT-006 | attributes/kinds/kind_attributes、独立三库入口 | shared_attribute_has_one_definition_and_independent_kind_settings 通过；浏览器待验收 |
| MAT-007 | catalog.js renderItemRows | 模拟 DOM 验证公共列/专有列、0 值与隐藏列；真实布局待验收 |
| EXT-004 | 任意 list 对象和 reference 属性 | arbitrary_complex_objects_keep_identity_and_nested_references 通过 |
| DOC-001/002/003 | files.rs、files/attachments 表、file 类型、files.js | 可读路径、原名、复用、重启下载、权限/路径校验通过；无全文解析 |
| DB-001 | store migrate_v1 / persist / schema 2 | 无损、幂等、冲突 ID 重映射及失败回滚通过 |
| API-001/002 | attributes 接口及 list_attributes 工具、文件授权接口 | 新增属性写入/上传拒绝测试通过；具体 AI 客户端待联调 |

## 取消访问密钥（2026-11-28）

依据用户“去掉那些 key”，移除 admin-key/reader-key 生成与读取、Bearer 校验、会话接口和前端登录/角色分支；启动直接进入物料库。MCP 仍只有查询工具，拒绝写工具调用；管理 REST API 则不区分身份，允许无密钥读写，不能再将其描述为对 AI 身份强制只读。保留原有跨站 Origin 检查、业务校验和事务约束。此变更覆盖本文前面旧密钥模式的描述。

## 2026-11-28 UX-R01 第一批修正

UX-F01～UX-F09 的实现位置、验收行为及状态见 [usability-review.md](usability-review.md) 实施表；测试位于 tests/ui.test.mjs 与 src/tests.rs 的 item_details_and_stock_save_atomically_and_reject_stale_drafts。自动化通过与真实浏览器验收分别记录，不将剩余项标为完成。

UX-F10：类型选择即时联动 → static/catalog.js/editAttribute → tests/ui.test.mjs 的枚举切换回归；模拟验证通过，真实浏览器待验收。

UX-F11 → static/app.js、catalog.js、files.js → tests/ui.test.mjs 新增五项回归通过；浏览器验收待完成。

## v0.6 新建与引用

| 需求 | 设计与实现 | 验证 |
|---|---|---|
| WF-01 新建向导 | creation-workflow.md，catalog.js，item-editor.js，place-editor.js | 种类配置、步骤往返、普通物料和零数量、资料对象跳步 |
| WF-02 大量候选值 | catalog.js，value-picker.js，model.rs | 500 项批量导入、筛选和多选，重开保序 |
| WF-03 临时建档回填 | item-editor.js，place-editor.js，catalog.js | 补建厂商后回到原字段，最终物料与分位置数量一次提交 |
| REF-01 引用完整性 | model.rs，store.rs，api.rs，references.js | 共享厂商、不同角色、直接和间接成环、并发互指、旧库修复 |

业务行为已自动验证，浏览器实际布局与原生控件验收待完成。具体环境与测试范围见 verification.md。

UX-F12 → uiux.md → app.js、catalog.js、item-editor.js、place-editor.js、value-picker.js、references.js → tests/ui.test.mjs 与 tests/value-picker.test.mjs 验证首次录入、筛选恢复、快捷建档和选择数量的行为。

| 编号 | 已确认的操作 | 实现与回归测试 |
|---|---|---|
| UX-F13 | 总览新建时选择种类，具体种类与限定目标的入口沿用其上下文。建种类时选用或新建属性。 | item-editor.js、catalog.js。ui.test.mjs 覆盖总览、特定种类、任意目标和临时建档。 |
| UX-F14 | 在已选记录上按需填写关联说明，同一属性可以重复选用记录。 | value-picker.js、references.js。value-picker.test.mjs 覆盖旧说明与替换目标，ui.test.mjs 覆盖重复选用。 |
| UX-F15 | 在存放明细中修改某个位置的数量，可以改为零。 | app.js。ui.test.mjs 检查只修改指定位置及更新合计。 |

CAT-01 → requirements.md、database-v2.md、uiux.md → model.rs、store.rs、api.rs、catalog.js、item-editor.js、app.js、value-picker.js → 同种类跨库建档与旧库同名种类迁移回归。

FLD-01 → requirements.md、database-v2.md、uiux.md → model.rs、store.rs、api.rs、catalog.js、item-editor.js、references.js、files.js → 开发板厂商独立筛选、同一记录复用、旧库迁移与重开回归。

| 需求 | 主要实现 | 已通过的回归 |
|---|---|---|
| ORG-01 | organize.js、catalog.js、item-editor.js、app.js、api.rs | 一项属性绑定三字段时去重计数，停用字段保留旧值，默认查询排除旧值，编辑其他字段仍保留旧值 |
| ORG-02 | model.rs、store.rs、organize.js | 有引用的属性拒绝回收，属性停用阻止新增绑定，恢复原编号，必填空缺校验，schema 4 升级两次打开 |
| ORG-03 | organize.rs、store.rs、api.rs、organize.js | 原值拆到多个去向，目标单值冲突、部分提交、草稿重开、同批版本冲突全部回滚 |

CAT-02 → requirements.md、hierarchy-workflow-proposal.md → 需求已确认，设计待确认。验收包括直接建立未分类记录、迁空后删除种类，以及物料与基础资料混用一个种类时的批量迁移。

REF-02 → requirements.md、uiux.md、uiux/inventory-workspace.html。需求已确认，交互原型已调整；正式程序待实现。

ORG-01、ORG-02（v0.9.1）按已评审原型更新正式属性库。每行展示去重计数，就地展开使用者；删除空闲属性后可撤销到操作前状态。有引用时定位到种类角色、记录字段或停用字段的旧值。沿用 schema 5 和服务端写入校验。

## 2026-12-01 第一轮

CAT-02（未分类建档）、MAT-008、MAT-009、MAT-007（回归）对应 [第一轮需求及验收场景](requirements.md#2026-12-01-第一轮--先登记再归类) 和 [数据库设计提案](database-v2.md#先登记再归类的数据库设计提案)。当前为架构评审阶段。已运行现有 Rust 基线测试，33 项通过；新增场景待实现并验证。

MAT-010 对应 [自动纳入同名属性](database-v2.md#建类时自动纳入同名属性)。验收覆盖两颗电容生成一个容量字段、原值分别显示、新物料字段为空，以及多角色厂商和类型冲突时保留原值。需求已记录，架构待确认，功能待实现。

MAT-007、MAT-010、REF-02 补充公共范围和空值验收：一颗电容填写耐压、另一颗留空，两者都能归类；未分类物料归类后通用资料引用仍指向原对象。用户已同意[公共字段和归类方案](database-v2.md#物料公共属性)，进入界面评审。

DB-003 对应[后续版本如何迁移](database-v2.md#后续版本如何迁移)。0.9.2 的版本识别与拒写保护在 src/store.rs，状态接口在 src/api.rs 共用版本号。真实 redb 兼容性回归见 src/tests.rs 和 src/tests/schema_five_fixture.rs。下一版分类关系的物理转换待实现。

### v0.10.0 实施记录

| 需求 | 实现 | 验收覆盖 |
|---|---|---|
| CAT-02（未分类）、MAT-007～010 | model.rs、classify.rs、store.rs、intake.js、item-editor.js | 名称建档、公共及本条字段、跨页选中物料建类、同名可换算数值归入一列、角色冲突保留原值、已有种类补必填值、零与空值。种类层级和多分类操作仍在后续轮次。 |
| REF-02 | model.rs、references.js、intake.js、files.js | 通用资料引用与角色引用各有记录，物料归类后仍可查阅所关联的资料。 |
| DB-003 | store.rs、tests/schema_five_fixture.rs、tests.rs | 物理旧库 1～5 转换，校验失败回滚，关闭重开后角色、附件、库存、草稿保持。 |
| API-001 | api.rs、mcp.rs、mcp_tools.rs | MCP 版本协商、工具发现、按角色与字段来源选型、空值筛选、只读及旧库的稳定 ID。验证范围见 verification.md。 |

### UI-NET-01 保存和上传时连接中断

| 阶段 | 确认结论与验收标准 | 状态 |
|---|---|---|
| 需求 | 普通保存或附件上传遇到连接中断即结束请求。保留当前输入。连接恢复后仅由用户手动再次提交。服务端返回的校验错误继续显示具体原因。 | 用户已确认 |
| 架构 | 两类写入共用前端连接异常处理，结束时解除保存状态。涉及 static/app.js 和 static/files.js。 | 用户已确认 |
| 界面 | 沿用现有错误提示位置，仅显示“连接已断开”。表单和当前选择保留，控件恢复可操作。 | 用户已确认 |
| 验证 | 模拟保存和上传期间断线，核对提示、输入、按钮状态及请求次数；另验证校验错误。 | 已完成，见 tests/ui.test.mjs 及 verification.md |
