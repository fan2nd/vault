# 标签数据边界 v1

vault 1.0.0 的标签导出格式编号为 `1`，沿用已有适配器识别的 `component-stock.labels` 和原有字段。适配器按导出数据的 `schema` 和 `version` 选择解析方式。

`POST /api/labels`，无需密钥。请求：

```json
{"targets":[{"kind":"item","id":"物料UUID"},{"kind":"place","id":"位置UUID"},{"kind":"container","id":"盒子实例UUID"}]}
```

一次 1～500 个目标。返回 `schema: "component-stock.labels"`、`version: 1` 和 `items`。每项包含 entity_type、id、name、code、uri。

稳定身份使用完整 UUID / `inventory:类型:UUID`。code 是 UUID 前八位的阅读辅助，不能作为唯一主键。名称与位置路径为导出时快照。当前 uri 是对象身份编码，不是可点击网页或已注册的系统协议。

核心不含设备类型、纸张尺寸、打印机地址、密钥或驱动命令。外部适配器自行排版、生成条码或二维码并调用设备。数据导出不代表已打印；本版本不实现适配器、扫描导航或打印任务队列。
