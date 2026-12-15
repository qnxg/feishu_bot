# feishu_bot

使用 Rust 开发的飞书反馈管理机器人，对接易千工作台，通过 RabbitMQ 接收新反馈，并在指定群聊中提供反馈处理、快捷回复和交互卡片功能。

## 首次部署初始化

在 `config.toml` 所在目录运行 `cargo run --bin init_bot`。工具使用 `[database].path` 指向的 SQLite 文件，并提示输入首位管理员的飞书 `open_id` 和姓名。已有管理员时会直接跳过。

使用 Docker Compose 部署时，将服务配置为包含 `init_bot` 的新镜像，并将数据库放在挂载的 `/app/data` 下。在 Compose 文件所在目录运行：

```sh
docker compose run --rm --no-deps --entrypoint /app/init_bot bot
```
