# 缓存作用域与禁直写库

排查「写了看不见 / 改类型不生效 / 想直接 update 表」时先定：**哪个缓存域、哪个进程、数据从哪来**。

## 缓存分域（别混着清）

| 域 | 典型 | 何时怀疑 |
|----|------|----------|
| POM ObjectCache | MethodServer 持久化层对象缓存 | API/页面读到旧对象；事务刚提交另一请求仍旧 |
| 类型/枚举元数据 | `TypeDefinitionCache2`、枚举/结构化枚举缓存 | SoftType/IBA/枚举改了界面仍旧 |
| 主体 | 用户/组/组织缓存（可有 TTL） | LDAP/目录改了成员关系仍旧 |
| SessionContext | 每 MS 一层；SM 可做跨 MS 复用 | RMI/会话上下文异常（集群另议） |

观测：Server Status → Monitoring Tools → **Windchill Cache Statistics**（容量、hits/misses，按同一 JVM 采样）。容量调优见 Configuration Assistant / `wt.cache.size.*`（改法走 xconf，见 [config-properties.md](config-properties.md)）。

## 事务边界

嵌套 `wt.pom.Transaction`：**只有最外层 `commit` 才真正提交 DB**。要「提交后再干」用 `Transaction.addTransactionListener`（文档示例含清内存对象、触发后台）。内层 commit 不算业务已落库。

## 禁直写库（架构不变量，不是习惯）

业务写必须走平台 API（`Helper` → `PersistenceHelper` → Service → POM → JDBC）。直写库会同时破坏：

1. **ObjectCache** 与读路径一致性  
2. **ServiceEvent / Listener**（WIP、生命周期、索引、否决链）  
3. **乐观锁 / updateCount**  
4. **OID / 引用语义**（含工作副本与公共区）  
5. **异步后果**（索引队列、通知、队列入队）

只读核对用 `wc db`；改数据用 `wc api` / 业务 API。直写后出现「库里有、页面旧、Keyword 搜不到」是预期现象，不是再清一次缓存就能补齐事件链。

相关：[oid-query.md](oid-query.md) · [event-listeners.md](event-listeners.md) · [index-search-solr.md](index-search-solr.md) · [versioning-wip.md](versioning-wip.md)
