# 部署与生效

## 常见构建动作

| 改动 | 典型动作 |
|------|----------|
| 普通 Java | 编译到 codebase；重启 MethodServer（常见） |
| RB | resource build |
| xconf | 拷贝 conf + `xconfmanager` / ant xconf |
| Action / MVC / JSP | 拷贝 codebase；通常重启 |
| LoadFile（类型/流程/LC/OIR） | 服务器 `LoadFileSet` 等导入 |
| Persistable model | 建模 / registry 合并 + DDL；勿当普通 javac |
| 资源 / wtCustom | 按项目 ant 目标 |

以当前仓库 `build.xml` 为准；不同项目 target 名与排除规则不同。

## 高频「改了不生效」原因

1. **filecopy `overwrite="false"`**：服务器已有旧文件时新文件可能拷不进去。
2. **关键配置被排除复制**：如 `custom-actions.xml`、`custom-actionModels.xml`、`config/mvc/custom.xml` 由现场手工维护，ant 不覆盖。
3. **xconf 未合并**：Filter / DataUtility / REST / Listener 改完未执行 xconf。
4. **未重启**：class、部分配置需重启 MethodServer / 清缓存。
5. **LoadFile 未导入**：仓库有 XML ≠ 现网模板/类型已更新。
6. **model / src_gen**：被 javac exclude；走独立建模流程。
7. **环境变体文件**：`_SC` / `_pro` / 现场增量等需确认当前生效的是哪一份。
8. **前端产物与源分离**：源码修改后需按项目流程打包/加密/合并，否则现网仍读旧产物。

## 排障小提示

- 异常信息里的**资源/资料编号**有助于在代码与 RB 中定位抛错点。
- PDF/iText 富文本若出现 `CJKFont.getWidth` 越界：内容常含字库无法映射的脏字符（粘贴空白等），先清数据再预览。

## 验证最小集

- 入口是否出现（菜单、URL、过滤器结果）
- 成功路径副作用（保存、状态、队列、出站）
- 失败路径反馈与日志
- 权限 / principal / 事务是否恢复
- 相关注册是否仍指向所改类
