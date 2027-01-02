import 'package:flutter/material.dart';

class Track {
  const Track({
    required this.title,
    required this.artist,
    required this.cover,
    required this.duration,
  });

  final String title;
  final String artist;
  final String cover;
  final Duration duration;
}

class MediaPlayer extends StatefulWidget {
  const MediaPlayer({
    super.key,
    required this.track,
    required this.onPrevious,
    required this.onNext,
  });

  final Track track;
  final VoidCallback onPrevious;
  final VoidCallback onNext;

  @override
  State<MediaPlayer> createState() => _MediaPlayerState();
}

class _MediaPlayerState extends State<MediaPlayer> {
  double _position = 0;
  bool _playing = false;
  bool _liked = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final track = widget.track;
    final total = track.duration.inSeconds.toDouble();
    return Scaffold(
      appBar: AppBar(title: const Text('Now playing')),
      body: Padding(
        padding: const EdgeInsets.all(24),
        child: Column(
          spacing: 16,
          children: [
            Expanded(
              child: Center(
                child: AspectRatio(
                  aspectRatio: 1,
                  child: ClipRRect(
                    borderRadius: BorderRadius.circular(16),
                    child: Image.asset(track.cover, fit: BoxFit.cover),
                  ),
                ),
              ),
            ),
            Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        track.title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.titleLarge,
                      ),
                      Text(
                        track.artist,
                        style: theme.textTheme.bodyLarge?.copyWith(
                          color: theme.colorScheme.onSurfaceVariant,
                        ),
                      ),
                    ],
                  ),
                ),
                IconButton(
                  icon: Icon(_liked ? Icons.favorite : Icons.favorite_border),
                  tooltip: _liked ? 'Unlike' : 'Like',
                  onPressed: () => setState(() => _liked = !_liked),
                ),
              ],
            ),
            Slider(
              value: _position,
              max: total,
              onChanged: (value) => setState(() => _position = value),
            ),
            Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [Text(_clock(_position)), Text(_clock(total))],
            ),
            Row(
              mainAxisAlignment: MainAxisAlignment.spaceEvenly,
              children: [
                IconButton(
                  icon: const Icon(Icons.skip_previous),
                  tooltip: 'Previous',
                  onPressed: widget.onPrevious,
                ),
                IconButton(
                  icon: Icon(_playing ? Icons.pause_circle : Icons.play_circle),
                  iconSize: 64,
                  tooltip: _playing ? 'Pause' : 'Play',
                  onPressed: () => setState(() => _playing = !_playing),
                ),
                IconButton(
                  icon: const Icon(Icons.skip_next),
                  tooltip: 'Next',
                  onPressed: widget.onNext,
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}

String _clock(double value) {
  final seconds = '${value.toInt() % 60}'.padLeft(2, '0');
  return '${value ~/ 60}:$seconds';
}
