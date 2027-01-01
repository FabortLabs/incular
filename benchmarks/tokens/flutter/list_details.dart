import 'package:flutter/material.dart';

class Contact {
  const Contact({
    required this.name,
    required this.role,
    required this.email,
    required this.phone,
  });

  final String name;
  final String role;
  final String email;
  final String phone;
}

class ListDetails extends StatefulWidget {
  const ListDetails({
    super.key,
    required this.contacts,
    required this.onMessage,
  });

  final List<Contact> contacts;
  final ValueChanged<Contact> onMessage;

  @override
  State<ListDetails> createState() => _ListDetailsState();
}

class _ListDetailsState extends State<ListDetails> {
  int? _selected;

  @override
  Widget build(BuildContext context) {
    final wide = MediaQuery.sizeOf(context).width >= 720;
    final selected = _selected;
    final list = ListView.builder(
      itemCount: widget.contacts.length,
      itemBuilder: (context, index) {
        final contact = widget.contacts[index];
        return ListTile(
          leading: CircleAvatar(child: Text(contact.name[0])),
          title: Text(contact.name),
          subtitle: Text(contact.role),
          selected: index == selected,
          onTap: () => setState(() => _selected = index),
        );
      },
    );
    final details = selected == null
        ? const Center(child: Text('Select a contact'))
        : _ContactDetails(
            contact: widget.contacts[selected],
            onMessage: widget.onMessage,
          );
    return Scaffold(
      appBar: AppBar(
        title: const Text('Contacts'),
        leading: !wide && selected != null
            ? BackButton(onPressed: () => setState(() => _selected = null))
            : null,
      ),
      body: wide
          ? Row(
              children: [
                SizedBox(width: 320, child: list),
                const VerticalDivider(width: 1),
                Expanded(child: details),
              ],
            )
          : selected == null
          ? list
          : details,
    );
  }
}

class _ContactDetails extends StatelessWidget {
  const _ContactDetails({required this.contact, required this.onMessage});

  final Contact contact;
  final ValueChanged<Contact> onMessage;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return SingleChildScrollView(
      padding: const EdgeInsets.all(24),
      child: Column(
        spacing: 12,
        children: [
          CircleAvatar(radius: 40, child: Text(contact.name[0])),
          Text(contact.name, style: theme.textTheme.headlineSmall),
          Text(
            contact.role,
            style: TextStyle(color: theme.colorScheme.onSurfaceVariant),
          ),
          ListTile(
            leading: const Icon(Icons.email_outlined),
            title: Text(contact.email),
            subtitle: const Text('Work'),
          ),
          ListTile(
            leading: const Icon(Icons.phone_outlined),
            title: Text(contact.phone),
            subtitle: const Text('Mobile'),
          ),
          FilledButton.icon(
            onPressed: () => onMessage(contact),
            icon: const Icon(Icons.chat_outlined),
            label: const Text('Message'),
          ),
        ],
      ),
    );
  }
}
