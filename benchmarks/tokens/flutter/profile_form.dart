import 'package:flutter/material.dart';

const _countries = ['Brazil', 'Germany', 'India', 'Japan', 'United States'];

class Profile {
  const Profile({
    this.name = '',
    this.email = '',
    this.bio = '',
    this.country,
    this.newsletter = false,
  });

  final String name;
  final String email;
  final String bio;
  final String? country;
  final bool newsletter;
}

class ProfileForm extends StatefulWidget {
  const ProfileForm({super.key, required this.initial, required this.onSave});

  final Profile initial;
  final ValueChanged<Profile> onSave;

  @override
  State<ProfileForm> createState() => _ProfileFormState();
}

class _ProfileFormState extends State<ProfileForm> {
  final _form = GlobalKey<FormState>();
  late final _name = TextEditingController(text: widget.initial.name);
  late final _email = TextEditingController(text: widget.initial.email);
  late final _bio = TextEditingController(text: widget.initial.bio);
  late String? _country = widget.initial.country;
  late bool _newsletter = widget.initial.newsletter;
  bool _submitted = false;

  @override
  void dispose() {
    _name.dispose();
    _email.dispose();
    _bio.dispose();
    super.dispose();
  }

  void _save() {
    setState(() => _submitted = true);
    if (!_form.currentState!.validate()) return;
    widget.onSave(
      Profile(
        name: _name.text,
        email: _email.text,
        bio: _bio.text,
        country: _country,
        newsletter: _newsletter,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final filled = _name.text.isNotEmpty && _email.text.isNotEmpty;
    return Scaffold(
      appBar: AppBar(title: const Text('Edit profile')),
      body: SingleChildScrollView(
        padding: const EdgeInsets.all(24),
        child: Form(
          key: _form,
          autovalidateMode: _submitted
              ? AutovalidateMode.always
              : AutovalidateMode.disabled,
          onChanged: () => setState(() {}),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 16,
            children: [
              TextFormField(
                controller: _name,
                decoration: const InputDecoration(labelText: 'Name'),
                validator: (value) =>
                    value!.trim().isEmpty ? 'Enter your name' : null,
              ),
              TextFormField(
                controller: _email,
                keyboardType: TextInputType.emailAddress,
                decoration: const InputDecoration(labelText: 'Email'),
                validator: (value) =>
                    value!.contains('@') ? null : 'Enter a valid email',
              ),
              TextFormField(
                controller: _bio,
                maxLines: 4,
                decoration: const InputDecoration(labelText: 'Bio'),
              ),
              DropdownButtonFormField(
                initialValue: _country,
                decoration: const InputDecoration(labelText: 'Country'),
                items: [
                  for (final country in _countries)
                    DropdownMenuItem(value: country, child: Text(country)),
                ],
                onChanged: (value) => setState(() => _country = value),
                validator: (value) =>
                    value == null ? 'Choose a country' : null,
              ),
              CheckboxListTile(
                title: const Text('Send me the newsletter'),
                value: _newsletter,
                onChanged: (value) => setState(() => _newsletter = value!),
              ),
              FilledButton(
                onPressed: filled ? _save : null,
                child: const Text('Save'),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
