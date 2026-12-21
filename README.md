# feishu_bot

使用 Rust 开发的飞书反馈管理机器人，对接易千工作台，通过 RabbitMQ 接收新反馈，并在指定群聊中提供反馈处理、快捷回复和交互卡片功能。

## 首次部署初始化

在 `config.toml` 所在目录运行 `cargo run --bin init_bot`。工具使用 `[database].path` 指向的 SQLite 文件，并提示输入首位管理员的飞书 `open_id` 和姓名。已有管理员时会直接跳过。

使用 Docker Compose 部署时，将服务配置为包含 `init_bot` 的新镜像，并将数据库放在挂载的 `/app/data` 下。在 Compose 文件所在目录运行：

```sh
docker compose run --rm --no-deps --entrypoint /app/init_bot bot
```

## RabbitMQ 队列配置与升级

两个任务都发送到 `[bot].target_chat_id`。反馈任务会直接展示详情卡，可能包含联系方式、附图和回复记录。部署前请核对目标群。群内指令和卡片操作仍由 `[access.chats.<群 ID>]` 控制。

从旧版本升级时，先按下表移动原有的 `url` 和 `queue`，再删除顶层 `[rabbitmq]` 和 `message_format`。保留旧节会导致启动校验失败。完整配置见 [config.example.toml](config.example.toml)。

| 原有模式 | 新的队列配置节 | 开关 |
| --- | --- | --- |
| `message_format = "feedback"` | `[plugins.feedback_manager.rabbitmq]` | 启用 `[plugins.feedback_manager]`，在队列配置节中设置 `enabled = true`，并保留 `[yqwork]` |
| `message_format = "text"` 或未指定模式 | `[plugins.rabbitmq_forwarder.rabbitmq]` | 在 `[plugins.rabbitmq_forwarder]` 中设置 `enabled = true` |

- 旧配置里的 `[plugins.rabbitmq_forwarder].enabled` 现在只控制纯文本转发。只发反馈时请将它改为 `false`，避免启动第二个消费者。
- 反馈插件默认开启。省略反馈队列配置或将其 `enabled` 设为 `false`，仍可使用反馈指令和卡片。关闭反馈插件会同时停止反馈消费。
- 纯文本插件默认关闭。只做纯文本转发时可关闭反馈插件并省略 `[yqwork]`。
- 两个任务可以同时开启，但不能共用同一队列。启动时按主机、端口、虚拟主机和队列名检查冲突，不解析不同域名是否指向同一集群。
- 保留原来的 SQLite 文件和挂载路径，已有反馈消息关联与快捷回复无需迁移。
