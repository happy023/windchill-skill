# Index Search / Solr（搜不到怎么拆）

Keyword / 全局搜索读的是 **Windchill Index Search 异步维护的索引**；Solr 存可重建的字段。对象与权限仍在 Windchill。

```text
写入：对象变更 → Indexable + 索引规则 → 索引队列 → IndexObjectBuilder → Solr
读取：Keyword → Index Search → Solr 命中 → Windchill 再按版本规则与 ACL 过滤
```

## 排障口诀（按序）

1. **类是否 Indexable** — 标准 Part/Doc 经 `RevisionControlled` 已具备；自建硬类型要接能力。
2. **域/类型/生命周期有无有效索引规则** — Policy Administration → Indexing Rules；用 **View Indexing Lists** 看对象落在哪个集合。
3. **队列有没有跑** — 常见 `IndexQueue*` / `Bulk Indexing Queue` / `BulkIndex*`；目标方法多为 `StandardIndexPolicyManager.updateIndexer` / `removeFromIndexer`。Keyword 结果可以晚于写库。
4. **Builder 有没有把字段写进索引** — 默认 `wt.index.builder.DefaultIndexObjectBuilder`；定制属性看 `setAdditionalAttributes` / `SearchableAttributesByType` / `wt.index.excludeAttributes`。
5. **Solr / Index Search 是否可用** — Keyword **无 DB 回退**；引擎挂了关键词永远空。交叉验证：清空 Keyword，只靠类型+属性条件（走 DB）。
6. **权限** — 索引规则管「进哪个集合」；ACL 管「当前用户看不看得见」。Solr 命中后仍可能被滤掉。
7. **分词 / stopwords** — 对象在库、属性条件能查到，但 **Keyword 用完整编号搜不到**时，查 Solr 分词是否把编号段切没。

### stopwords 切掉编号段（典型）

默认英文停用词表里常有**单字母**行（如单独的 `s`）。编号含该段时（形如 `…S-0883`：点后是 `S-` + 数字），索引只生成到停用词前，**后缀 token 进不了索引** → 完整号 Keyword 无命中；Solr 管理页也常搜不到同一串。

处理（维护窗口）：

1. 打开 Index Search / Solr 核心配置下的 `stopwords`（常见相对路径含 `wblib/conf/stopwords/stopwords_en.txt`，以现场为准）。
2. 删掉会误伤编号的单字母（或按现场词表策略调整）；保存。
3. **重启 Solr / Index Search**，再对该对象（或受影响集合）**重建索引**。

改 stopwords 只影响之后写入/重建的文档；未重索引的旧文档仍按旧分词。交叉验证：同一编号用类型+属性高级搜索（走 DB）能出、Keyword 不能出 → 优先怀疑分词/停用词，而非「没索引规则」。

`INDEXSTATUS`（`CORENAME` / `UFID` / `STATUS` / `VERIFIED`）是 Windchill 侧状态，不能当 Solr 文档量。批量重建用 Bulk Index Tool；规则变了可重建对应库。

## 平台如何入队（勿直写库）

启用索引时平台挂三类监听（经 API 保存才走）：`POST_STORE`/`POST_MODIFY`、检入前后、`POST_UPLOAD` 等。**SQL 直插/改表不会触发**，对象可存在但 Keyword 永远搜不到。见 [persistence-cache.md](persistence-cache.md)、[event-listeners.md](event-listeners.md)。

## 建模侧相关

新顶层类型可能还要注册可搜索类型 / 文件夹浏览器条目，见 [persistence-modeling.md](persistence-modeling.md)。属性进不进索引与 SoftType「可搜索」配置、Builder、策略三者都有关。

## 版本注意

WC10.x 常见 MS/BG 内嵌 Solr；11+ 多见独立 Index Search Client/Server（Standalone 或 SolrCloud）。排障先确认本环境部署形态，勿假定进程在 MethodServer 里。
