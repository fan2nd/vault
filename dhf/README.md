# DHF 文档目录 · vault 1.0.0

程序与下表六份现行文档统一从 1.0.0 编号。正式数据库格式和标签导出格式均从 1 编号。已有标签使用相同的 `component-stock.labels` 格式 1。REST 沿用 `/api/…` 路径，MCP 的 `serverInfo.version`、网页客户端的 `clientInfo.version` 与程序同版。MCP 协议日期、JSON-RPC 2.0、JSON Schema 方言、第三方依赖版本均遵循各自规范。数据库只使用原有版本字段，兼容的旧 schema 6 可采用正式格式号，不兼容库会报告错误，原型与验证记录按实际发生时的版本存档。记录修订号用于识别并发编辑，沿用每条记录原有的数值。

| 编号 | 文档 | 状态 |
|---|---|---|
| REQ-001 | [需求说明](requirements.md) | MCP 日常维护与管理操作共用免密地址 |
| ARC-001 | [实施架构](architecture.md) | MCP 查询、写入与业务事务 |
| DB-002 | [数据库设计](database-v2.md) | 正式格式 1、分类与字段、事务升级和文件保存 |
| UX-001 | [UI/UX 设计](uiux.md) | 建档、查询与维护入口 |
| TR-001 | [需求跟踪](traceability.md) | 需求与实施、验收的对应关系 |
| VR-001 | [验证记录](verification.md) | 分版本记录业务、界面、迁移与接口验证 |

## 历史设计与实施记录

旧设计保存在 [archive/previous-design.md](archive/previous-design.md)，其中过时的桌面 GUI、SQLite 和出入库流程不作为本版本依据。静态页面稿保存在 `uiux/`，它们是设计示例而非运行验证证据。

项目 crate 和可执行文件现名为 `vault`，发布路径 `release/vault`；历史记录中的旧名称对应更名前版本。

[UX-R01 易用性审查及第一批实施记录](usability-review.md)：UX-F01～UX-F09 的状态与剩余事项。

[新建向导与引用设计](creation-workflow.md) 已随 v0.6.0 实施，涉及 WF-01～WF-03、REF-01。

[成熟系统交互参考](reference-systems.md) 对照 InvenTree、Akeneo PIM 和 Baserow，记录 v0.6.2 交互调整的依据。

v0.9 的属性维护、整理草稿与分批迁移对应 ORG-01～ORG-03，见需求跟踪表及验证记录。

v0.10.0 已实现第一轮建档和只读 MCP 选型查询。[数据库设计](database-v2.md#schema-6-实际存储)记录新表及升级行为，[离线交互原型](uiux/intake-review.html)保留评审时的操作示例。
