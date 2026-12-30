import 'package:flutter/material.dart';

class CitySearch extends StatefulWidget {
  const CitySearch({super.key, required this.cities, required this.onSelected});

  final List<String> cities;
  final ValueChanged<String> onSelected;

  @override
  State<CitySearch> createState() => _CitySearchState();
}

class _CitySearchState extends State<CitySearch> {
  final _query = TextEditingController();

  @override
  void dispose() {
    _query.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final query = _query.text.trim();
    final matches = widget.cities
        .where((city) => city.toLowerCase().contains(query.toLowerCase()))
        .toList();
    return Scaffold(
      appBar: AppBar(title: const Text('Choose a city')),
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.all(16),
            child: TextField(
              controller: _query,
              autofocus: true,
              onChanged: (_) => setState(() {}),
              decoration: InputDecoration(
                hintText: 'Search cities',
                prefixIcon: const Icon(Icons.search),
                suffixIcon: query.isEmpty
                    ? null
                    : IconButton(
                        icon: const Icon(Icons.clear),
                        tooltip: 'Clear',
                        onPressed: () => setState(_query.clear),
                      ),
                border: const OutlineInputBorder(),
              ),
            ),
          ),
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 16),
            child: Text('${matches.length} of ${widget.cities.length} cities'),
          ),
          Expanded(
            child: matches.isEmpty
                ? _NoMatches(query: query)
                : ListView.builder(
                    itemCount: matches.length,
                    itemBuilder: (context, index) => ListTile(
                      leading: const Icon(Icons.location_city),
                      title: Text(matches[index]),
                      onTap: () => widget.onSelected(matches[index]),
                    ),
                  ),
          ),
        ],
      ),
    );
  }
}

class _NoMatches extends StatelessWidget {
  const _NoMatches({required this.query});

  final String query;

  @override
  Widget build(BuildContext context) {
    return Center(
      child: Column(
        mainAxisSize: MainAxisSize.min,
        spacing: 8,
        children: [
          const Icon(Icons.search_off, size: 48),
          Text('No cities match "$query"'),
          const Text('Check the spelling or try a shorter name.'),
        ],
      ),
    );
  }
}
