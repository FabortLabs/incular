import 'dart:math';

import 'package:flutter/material.dart';

class Stat {
  const Stat(this.label, this.value, this.change, this.icon);

  final String label;
  final String value;
  final double change;
  final IconData icon;
}

class Activity {
  const Activity(this.title, this.detail, this.time);

  final String title;
  final String detail;
  final String time;
}

class Dashboard extends StatelessWidget {
  const Dashboard({
    super.key,
    required this.stats,
    required this.orders,
    required this.activity,
    required this.onRefresh,
  });

  final List<Stat> stats;
  final List<(String, int)> orders;
  final List<Activity> activity;
  final VoidCallback onRefresh;

  @override
  Widget build(BuildContext context) {
    final titles = Theme.of(context).textTheme.titleMedium;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Dashboard'),
        actions: [
          IconButton(
            icon: const Icon(Icons.refresh),
            tooltip: 'Refresh',
            onPressed: onRefresh,
          ),
        ],
      ),
      body: SingleChildScrollView(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 16,
          children: [
            GridView.extent(
              maxCrossAxisExtent: 240,
              mainAxisSpacing: 12,
              crossAxisSpacing: 12,
              childAspectRatio: 1.6,
              shrinkWrap: true,
              physics: const NeverScrollableScrollPhysics(),
              children: [for (final stat in stats) _StatCard(stat)],
            ),
            Text('Orders this week', style: titles),
            _BarChart(orders),
            Text('Recent activity', style: titles),
            Card(
              child: Column(
                children: [
                  for (final item in activity)
                    ListTile(
                      title: Text(item.title),
                      subtitle: Text(item.detail),
                      trailing: Text(item.time),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _StatCard extends StatelessWidget {
  const _StatCard(this.stat);

  final Stat stat;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final change = stat.change;
    return Card(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Expanded(child: Text(stat.label)),
                Icon(stat.icon, size: 20, color: colors.primary),
              ],
            ),
            const Spacer(),
            Text(stat.value, style: theme.textTheme.headlineSmall),
            Text(
              '${change < 0 ? '' : '+'}${change.toStringAsFixed(1)}%',
              style: TextStyle(
                color: change < 0 ? colors.error : Colors.green,
                fontWeight: FontWeight.w600,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _BarChart extends StatelessWidget {
  const _BarChart(this.bars);

  final List<(String, int)> bars;

  @override
  Widget build(BuildContext context) {
    final color = Theme.of(context).colorScheme.primary;
    final highest = bars.fold(1, (highest, bar) => max(highest, bar.$2));
    return SizedBox(
      height: 180,
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.end,
        spacing: 8,
        children: [
          for (final (day, count) in bars)
            Expanded(
              child: Column(
                mainAxisAlignment: MainAxisAlignment.end,
                spacing: 4,
                children: [
                  Text('$count'),
                  Container(
                    height: 120 * count / highest,
                    decoration: BoxDecoration(
                      color: color,
                      borderRadius: BorderRadius.circular(4),
                    ),
                  ),
                  Text(day),
                ],
              ),
            ),
        ],
      ),
    );
  }
}
