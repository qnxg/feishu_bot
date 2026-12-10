# feishu_bot

使用 Rust 开发的飞书反馈管理机器人，对接易千工作台，通过 RabbitMQ 接收新反馈，并在指定群聊中提供反馈处理、快捷回复和交互卡片功能。

## 飞书应用配置

1. 在飞书开放平台创建企业自建应用，启用机器人能力。
2. 获取应用的 App ID 和 App Secret。
3. 配置应用权限：

   | 权限 | 用途 |
   | --- | --- |
   | `im:message:send_as_bot` | 以机器人身份发送、回复消息及更新卡片 |
   | `im:message.group_at_msg:readonly` | 接收群成员 @ 机器人的消息 |
   | `im:resource` | 上传图片资源 |

4. 在“事件与回调 → 事件配置”中选择长连接，订阅 `im.message.receive_v1`。
5. 在“事件与回调 → 回调配置”中选择长连接，订阅新版卡片回传交互 `card.action.trigger`。
6. 按后台要求发布应用配置，并将机器人添加到目标群。
7. 获取目标群的 `chat_id`，填入配置。可以使用飞书 API 调试台的群列表查询接口；该调试接口需另行申请相应群查询权限。

配置长连接订阅时，如果后台提示应用尚未建立连接，先启动程序，再保存订阅配置。权限和订阅变更后按后台要求重新发布。

详细的文档请移步：[接收消息](https://open.feishu.cn/document/server-docs/im-v1/message/events/receive)、[接收回调](https://open.feishu.cn/document/event-subscription-guide/callback-subscription/receive-and-handle-callbacks)、[上传图片](https://open.feishu.cn/document/server-docs/im-v1/image/create)。

## 本地配置

复制示例：

```bash
cp config.example.toml config.toml
```

修改 `config.toml`：

| 字段 | 说明 |
| --- | --- |
| `feishu.app_id` | 飞书应用 App ID |
| `feishu.app_secret` | 飞书应用 App Secret |
| `rabbitmq.url` | AMQP 连接地址，包含账号、端口和虚拟主机 |
| `rabbitmq.queue` | 机器人消费的队列名，需预先创建并完成绑定 |
| `rabbitmq.message_format` | `feedback` 为反馈 JSON 卡片转发；`text` 为原文转发 |
| `bot.target_chat_id` | 目标飞书群 ID，通常以 `oc_` 开头 |
| `bot.admin_open_ids` | 预留字段，目前未参与权限判断，可保留 `[]` |
| `yqwork.base_url` | 工作台 API 基础地址 |
| `yqwork.user_id` | 工作台用户的 ID |
| `yqwork.jwt_secret` | 与工作台服务端匹配的 JWT 签名密钥 |
| `database.path` | SQLite 文件路径 |

正常接收后端反馈时，将示例中的模式改为：

```toml
message_format = "feedback"
```

## 启动与停止

在项目根目录运行：

```bash
cargo run --locked
```

构建并运行发布版本：

```bash
cargo build --release --locked
./target/release/feishu_bot
```

RabbitMQ 的可重试连接错误每隔 3 秒重试；飞书长连接由 `feishu-ws` 管理重连，等待间隔取决于库默认值和飞书下发的连接配置。无法恢复的服务错误会触发故障通知尝试，并协调整体停止。

## 指令

在配置的目标群中，先 @ 机器人，再输入指令。指令与参数之间需要空格，例如 `回复 5313 已处理`。

| 指令 | 用途 |
| --- | --- |
| `ping` | 检查在线状态，返回 `pong` |
| `帮助` / `help` | 显示根据注册表生成的指令帮助 |
| `反馈列表` | 打开列表卡片；可通过按钮切换状态和翻页 |
| `查看 <反馈ID>` | 查看详情、状态、联系方式和回复记录 |
| `确认 <反馈ID>` | 标记为已确认、等待处理 |
| `回复 <反馈ID> <正文>` | 添加回复并返回最新详情卡片 |
| `解决 <反馈ID> [正文]` | 标记为已关闭；提供正文时先添加回复，再修改状态 |
| `图片 <反馈ID>` | 额外发送反馈附图 |
| `回复更新 #<名称> <正文>` | 新增或覆盖快捷回复 |
| `回复详情 #<名称>` | 查看快捷回复全文 |
| `回复列表` | 查看所有快捷回复名称与摘要 |
| `回复删除 #<名称>` | 删除快捷回复 |

### 引用消息

引用已关联反馈的机器人消息时，可以省略反馈 ID，但你仍然需要 @ 机器人：

```text
@机器人 查看
@机器人 确认
@机器人 回复 已经修复，请重新尝试。
@机器人 解决
@机器人 图片
```

引用关联的反馈 ID 优先于显式填写的 ID。对“回复”和“解决”，一旦引用匹配成功，指令后的全部内容都会作为正文，包括单个数字；引用未匹配时再按显式 ID 解析。

新反馈通知、详情结果及成功发送的反馈图片会触发关联保存。

### 快捷回复

```text
@机器人 回复更新 #缓存 请清理缓存后重新登录。
@机器人 回复 5313 #缓存
@机器人 解决 5313 #缓存
```

只有整段正文是 `#名称` 且名称不含空白时，才按快捷回复展开；

## 插件开关

各插件使用以下配置，省略时默认启用，修改后重启生效：

```toml
[plugins.basic]
enabled = true

[plugins.feedback_manager]
enabled = true

[plugins.rabbitmq_forwarder]
enabled = true
```

反馈管理插件的目录为 `plugins/feedback-manager`，crate 名为 `bot-plugin-feedback-manager`。旧的 `[plugins.feedback]` 仍可作为配置别名使用，新旧名称不要同时填写。关闭反馈管理后可以省略 `[yqwork]`，对应指令和卡片交互不再注册。

RabbitMQ 转发插件 `rabbitmq-forwarder`（crate：`bot-plugin-rabbitmq-forwarder`）负责反馈通知和纯文本转发。关闭转发后可以省略 `[rabbitmq]`，不会启动消费者。转发插件通过任务注册表登记后台任务；飞书事件监听由宿主直接登记框架任务。两者由宿主统一启动、取消及等待收尾，停机等待期限为 10 秒。

## 代码结构

```text
src/                         # 宿主：配置、插件组装与任务监管
crates/
├── bot-core/                # 飞书客户端、事件接入、指令/动作注册、事件去重、任务管理
└── bot-rabbitmq/            # 队列连接、消费、ACK、重连及连接关闭
shared/
└── feedback/               # 插件共用的消息与反馈 ID 关联存储
plugins/
├── basic/                  # ping、帮助及文字卡片模板
├── feedback-manager/       # 工作台反馈 API、指令、快捷回复、卡片与业务存储
└── rabbitmq-forwarder/     # 队列转发、通知卡片与队列配置
```

插件实现 `Plugin`，向 `PluginRegistrar` 提供指令、卡片动作和后台任务；宿主统一组装注册表。新增卡片交互通过动作名称注册，插件自行解析业务参数。采用编译时集成，不包含运行时动态插件加载。
