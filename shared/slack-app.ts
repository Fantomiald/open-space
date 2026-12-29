export const SLACK_COMMAND = '/snowkite';

export function slackAppAddress(words: { description: string; command: string; hint: string }): string {
  const manifest = {
    display_information: { name: 'Snowkite', description: words.description, background_color: '#1a1a1e' },
    features: {
      app_home: { home_tab_enabled: false, messages_tab_enabled: true, messages_tab_read_only_enabled: false },
      bot_user: { display_name: 'Snowkite', always_online: false },
      slash_commands: [{ command: SLACK_COMMAND, description: words.command, usage_hint: words.hint, should_escape: false }],
    },
    oauth_config: { scopes: { bot: ['chat:write', 'commands', 'files:read', 'files:write', 'im:history', 'reactions:write'] } },
    settings: {
      event_subscriptions: { bot_events: ['message.im'] },
      interactivity: { is_enabled: true },
      org_deploy_enabled: false, socket_mode_enabled: true, token_rotation_enabled: false,
    },
  };
  return `https://api.slack.com/apps?new_app=1&manifest_json=${encodeURIComponent(JSON.stringify(manifest))}`;
}
