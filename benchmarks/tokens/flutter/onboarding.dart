import 'package:flutter/material.dart';

const _pages = [
  (
    Icons.explore,
    'Find places',
    'Search thousands of cafes, parks and museums near you.',
  ),
  (
    Icons.bookmark,
    'Save favorites',
    'Keep the ones you like in lists and share them.',
  ),
  (
    Icons.notifications,
    'Stay up to date',
    'Get a note when a saved place has an event.',
  ),
];

class Onboarding extends StatefulWidget {
  const Onboarding({super.key, required this.onDone});

  final VoidCallback onDone;

  @override
  State<Onboarding> createState() => _OnboardingState();
}

class _OnboardingState extends State<Onboarding> {
  final _controller = PageController();
  int _index = 0;

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  void _next() {
    if (_index == _pages.length - 1) {
      widget.onDone();
    } else {
      _controller.nextPage(
        duration: const Duration(milliseconds: 300),
        curve: Curves.easeInOut,
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final last = _index == _pages.length - 1;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Welcome'),
        actions: [
          if (!last)
            TextButton(onPressed: widget.onDone, child: const Text('Skip')),
        ],
      ),
      body: Padding(
        padding: const EdgeInsets.all(24),
        child: Column(
          children: [
            Expanded(
              child: PageView(
                controller: _controller,
                onPageChanged: (index) => setState(() => _index = index),
                children: [
                  for (final (icon, title, body) in _pages)
                    _PageBody(icon: icon, title: title, body: body),
                ],
              ),
            ),
            Row(
              spacing: 8,
              children: [
                for (var i = 0; i < _pages.length; i++)
                  AnimatedContainer(
                    duration: const Duration(milliseconds: 200),
                    width: i == _index ? 24 : 8,
                    height: 8,
                    decoration: BoxDecoration(
                      color: i == _index
                          ? colors.primary
                          : colors.outlineVariant,
                      borderRadius: BorderRadius.circular(4),
                    ),
                  ),
                const Spacer(),
                FilledButton(
                  onPressed: _next,
                  child: Text(last ? 'Get started' : 'Next'),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

class _PageBody extends StatelessWidget {
  const _PageBody({
    required this.icon,
    required this.title,
    required this.body,
  });

  final IconData icon;
  final String title;
  final String body;

  @override
  Widget build(BuildContext context) {
    return Column(
      mainAxisAlignment: MainAxisAlignment.center,
      spacing: 16,
      children: [
        Icon(icon, size: 96, color: Theme.of(context).colorScheme.primary),
        Text(
          title,
          style: const TextStyle(fontSize: 28, fontWeight: FontWeight.w600),
        ),
        Text(body, textAlign: TextAlign.center),
      ],
    );
  }
}
