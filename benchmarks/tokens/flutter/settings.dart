import 'package:flutter/material.dart';

class Settings extends StatefulWidget {
  const Settings({
    super.key,
    required this.onOpenPrivacy,
    required this.onOpenLicenses,
    required this.onSignOut,
  });

  final VoidCallback onOpenPrivacy;
  final VoidCallback onOpenLicenses;
  final VoidCallback onSignOut;

  @override
  State<Settings> createState() => _SettingsState();
}

class _SettingsState extends State<Settings> {
  ThemeMode _themeMode = ThemeMode.system;
  double _textScale = 1;
  bool _push = true;
  bool _sounds = false;

  Future<void> _confirmSignOut() async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('Sign out?'),
        content: const Text('You will need your password to sign in again.'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: const Text('Sign out'),
          ),
        ],
      ),
    );
    if (confirmed ?? false) widget.onSignOut();
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: const Text('Settings')),
      body: ListView(
        children: [
          const _SectionTitle('Appearance'),
          ListTile(
            title: const Text('Theme'),
            trailing: DropdownButton(
              value: _themeMode,
              onChanged: (mode) => setState(() => _themeMode = mode!),
              items: const [
                DropdownMenuItem(
                  value: ThemeMode.system,
                  child: Text('System'),
                ),
                DropdownMenuItem(value: ThemeMode.light, child: Text('Light')),
                DropdownMenuItem(value: ThemeMode.dark, child: Text('Dark')),
              ],
            ),
          ),
          ListTile(
            title: const Text('Text size'),
            subtitle: Slider(
              value: _textScale,
              min: 0.8,
              max: 1.4,
              divisions: 6,
              label: '${(_textScale * 100).round()}%',
              onChanged: (value) => setState(() => _textScale = value),
            ),
          ),
          const Divider(),
          const _SectionTitle('Notifications'),
          SwitchListTile(
            title: const Text('Push notifications'),
            subtitle: const Text('Messages and mentions'),
            value: _push,
            onChanged: (value) => setState(() => _push = value),
          ),
          SwitchListTile(
            title: const Text('Sounds'),
            value: _sounds,
            onChanged: _push
                ? (value) => setState(() => _sounds = value)
                : null,
          ),
          const Divider(),
          const _SectionTitle('Account'),
          ListTile(
            leading: const Icon(Icons.privacy_tip_outlined),
            title: const Text('Privacy'),
            trailing: const Icon(Icons.chevron_right),
            onTap: widget.onOpenPrivacy,
          ),
          ListTile(
            leading: const Icon(Icons.description_outlined),
            title: const Text('Licenses'),
            trailing: const Icon(Icons.chevron_right),
            onTap: widget.onOpenLicenses,
          ),
          ListTile(
            leading: const Icon(Icons.logout),
            title: const Text('Sign out'),
            onTap: _confirmSignOut,
          ),
        ],
      ),
    );
  }
}

class _SectionTitle extends StatelessWidget {
  const _SectionTitle(this.title);

  final String title;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 24, 16, 8),
      child: Text(
        title,
        style: theme.textTheme.titleSmall?.copyWith(
          color: theme.colorScheme.primary,
        ),
      ),
    );
  }
}
