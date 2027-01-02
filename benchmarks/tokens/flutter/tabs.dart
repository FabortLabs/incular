import 'package:flutter/material.dart';

const _titles = ['Today', 'Inbox', 'Account'];
const _messages = [
  ('Grace', 'The build is green again'),
  ('Linus', 'Can you review my patch?'),
  ('Ada', 'Lunch on Thursday?'),
];

class HomeTabs extends StatefulWidget {
  const HomeTabs({super.key, required this.onSignOut});

  final VoidCallback onSignOut;

  @override
  State<HomeTabs> createState() => _HomeTabsState();
}

class _HomeTabsState extends State<HomeTabs> {
  int _tab = 0;
  int _unread = _messages.length;

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      appBar: AppBar(title: Text(_titles[_tab])),
      body: switch (_tab) {
        0 => const _Today(),
        1 => _Inbox(
          unread: _unread,
          onReadAll: () => setState(() => _unread = 0),
        ),
        _ => _Account(onSignOut: widget.onSignOut),
      },
      bottomNavigationBar: NavigationBar(
        selectedIndex: _tab,
        onDestinationSelected: (tab) => setState(() => _tab = tab),
        destinations: [
          const NavigationDestination(
            icon: Icon(Icons.today_outlined),
            selectedIcon: Icon(Icons.today),
            label: 'Today',
          ),
          NavigationDestination(
            icon: Badge(
              label: Text('$_unread'),
              isLabelVisible: _unread > 0,
              child: const Icon(Icons.inbox_outlined),
            ),
            label: 'Inbox',
          ),
          const NavigationDestination(
            icon: Icon(Icons.person_outlined),
            selectedIcon: Icon(Icons.person),
            label: 'Account',
          ),
        ],
      ),
    );
  }
}

class _Today extends StatelessWidget {
  const _Today();

  @override
  Widget build(BuildContext context) {
    return const Padding(
      padding: EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 16,
        children: [
          Text(
            'Good morning, Ada',
            style: TextStyle(fontSize: 24, fontWeight: FontWeight.bold),
          ),
          Card(
            child: ListTile(
              leading: Icon(Icons.event),
              title: Text('Design review'),
              subtitle: Text('10:30, Room 4'),
            ),
          ),
        ],
      ),
    );
  }
}

class _Inbox extends StatelessWidget {
  const _Inbox({required this.unread, required this.onReadAll});

  final int unread;
  final VoidCallback onReadAll;

  @override
  Widget build(BuildContext context) {
    return ListView(
      children: [
        for (final (sender, subject) in _messages)
          ListTile(
            leading: CircleAvatar(child: Text(sender[0])),
            title: Text(sender),
            subtitle: Text(subject),
          ),
        TextButton(
          onPressed: unread > 0 ? onReadAll : null,
          child: const Text('Mark all as read'),
        ),
      ],
    );
  }
}

class _Account extends StatelessWidget {
  const _Account({required this.onSignOut});

  final VoidCallback onSignOut;

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        spacing: 12,
        children: [
          const CircleAvatar(radius: 40, child: Icon(Icons.person)),
          const Text('Ada Lovelace'),
          const Text('ada@example.com'),
          OutlinedButton(onPressed: onSignOut, child: const Text('Sign out')),
        ],
      ),
    );
  }
}
