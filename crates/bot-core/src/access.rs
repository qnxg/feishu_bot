use std::collections::HashMap;

// 保存各群允许使用的插件
pub struct ChatAccessPolicy {
    chats: HashMap<String, Vec<String>>,
}

impl ChatAccessPolicy {
    pub fn new(chats: HashMap<String, Vec<String>>) -> Self {
        ChatAccessPolicy { chats }
    }

    pub fn allows_plugin(&self, chat_id: &str, plugin_id: &str) -> bool {
        if let Some(target_chat_plugins) = self.chats.get(chat_id) {
            for allowed_plugin in target_chat_plugins {
                if plugin_id == allowed_plugin {
                    return true;
                }
            }
        }

        false
    }

    pub fn contains_chat(&self, chat_id: &str) -> bool {
        return self.chats.contains_key(chat_id);
    }
}
