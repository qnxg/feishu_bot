use crate::{command::CommandRegistry, interaction::CardActionRegistry, task::TaskRegistry};

/*
目前bot核心提供了三种不同的能力：
PluginRegistrar
├── commands       指令
├── card_actions   卡片动作
└── tasks          后台任务
*/

// 核心注册器
pub struct PluginRegistrar<'a> {
    pub commands: &'a mut CommandRegistry,
    pub card_actions: &'a mut CardActionRegistry,
    pub tasks: &'a mut TaskRegistry,
}

pub trait Plugin: Send + Sync {
    fn id(&self) -> &'static str; // 插件标识

    // 把插件提供的能力登记到注册器
    fn register(&self, registrar: &mut PluginRegistrar<'_>) -> anyhow::Result<()>;
}
