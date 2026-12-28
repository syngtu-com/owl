# IMAP 2.4.1 兼容修正

基于 [imap 2.4.1](https://crates.io/crates/imap/2.4.1) 的库源码，原始归档 SHA-256 为 c617c55def8c42129e0dd503f11d7ee39d73f5c7e01eff55768b3879ff1d107d。保留原作者、说明及两份许可。构建清单去掉独立示例、集成测试和开发依赖。

- client.rs 新增有界的收信能力探测，兼容额外空白和大小写，仅完整能力词、匹配编号和成功结束共同确认 IDLE。其他命令沿用原解析器。
- client.rs 收到错位的命令编号时返回解析错误，调用方关闭会话。
- parse.rs 允许 EXAMINE 返回未带编号的 NO 提示，其余异常通过错误路径退出。
- extensions/idle.rs 握手成功后才允许 DONE，限时等待显式核验结束响应，失败后不在析构阶段重发。

变更由 Andersen 维护。升级上游时复查 owl-mail 的会话回放测试。
