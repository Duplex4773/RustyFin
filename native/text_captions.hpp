#pragma once
#include "media.hpp"
#include <limits>
#include <string_view>

namespace rf
{
using CaptionSink = void(__cdecl *)(void *, const uint8_t *, size_t);

// Media Engine pulls samples ahead of its presentation clock. Keep a bounded
// history for every text language so switching while paused needs no new read.
class TextCaptions
{
    struct Cue
    {
        int stream;
        double start, end;
        bool estimated_end;
        std::string text;
    };
    std::mutex mutex;
    std::vector<AVCodecID> formats;
    std::vector<double> first_after_seek;
    std::deque<Cue> cues;
    size_t bytes{};

  public:
    void configure(const AVFormatContext &input)
    {
        std::lock_guard lock(mutex);
        formats.assign(input.nb_streams, AV_CODEC_ID_NONE);
        first_after_seek.assign(input.nb_streams, -std::numeric_limits<double>::infinity());
        cues.clear();
        bytes = 0;
        for (unsigned i = 0; i < input.nb_streams; ++i)
        {
            const auto codec = input.streams[i]->codecpar->codec_id;
            if (codec == AV_CODEC_ID_SUBRIP || codec == AV_CODEC_ID_TEXT || codec == AV_CODEC_ID_MOV_TEXT ||
                (codec == AV_CODEC_ID_WEBVTT && strstr(input.iformat->name, "matroska")))
                formats[i] = codec;
        }
    }

    bool supports(int stream)
    {
        std::lock_guard lock(mutex);
        return static_cast<unsigned>(stream) < formats.size() && formats[stream] != AV_CODEC_ID_NONE;
    }

    void add(const AVPacket &packet, double start, double duration)
    {
        std::lock_guard lock(mutex);
        const auto codec = formats[packet.stream_index];
        if (codec == AV_CODEC_ID_NONE || packet.pts == AV_NOPTS_VALUE || packet.size <= 0 || packet.size > 65536)
            return;
        const uint8_t *data = packet.data;
        size_t size = static_cast<size_t>(packet.size);
        if (codec == AV_CODEC_ID_MOV_TEXT)
        {
            if (size < 2)
                return;
            size = static_cast<size_t>(data[0]) * 256 + data[1];
            if (size + 2 > static_cast<size_t>(packet.size))
                return;
            data += 2; // tx3g style boxes follow the length-prefixed text.
        }
        auto &first = first_after_seek[packet.stream_index];
        first = (std::min)(first, start);
        const std::string_view text(reinterpret_cast<const char *>(data), size);
        // A backward seek can deliver packets we have already retained.
        for (auto it = cues.rbegin(); it != cues.rend(); ++it)
        {
            if (it->stream != packet.stream_index)
                continue;
            if (it->start == start && it->text == text)
                return;
            if ((it->estimated_end || codec == AV_CODEC_ID_MOV_TEXT) && it->start < start)
                it->end = (std::min)(it->end, start);
        }
        if (!size)
            return;
        cues.push_back({packet.stream_index, start, start + (duration > 0 ? duration : 5.0),
                        duration <= 0, std::string(text)});
        bytes += size;
        while (bytes > 2 * 1024 * 1024 || cues.size() > 4096)
        {
            bytes -= cues.front().text.size();
            cues.pop_front();
        }
    }

    void seek(int64_t position)
    {
        std::lock_guard lock(mutex);
        // A cue that began before the new keyframe may never be delivered again.
        const double boundary = std::numeric_limits<double>::infinity();
        std::fill(first_after_seek.begin(), first_after_seek.end(), position > 0 ? boundary : -boundary);
    }

    // 0 = unsupported, 1 = covered, 2 = a seek may have skipped an active cue.
    int read(int stream, double position, CaptionSink sink, void *context)
    {
        std::lock_guard lock(mutex);
        if (static_cast<unsigned>(stream) >= formats.size() || formats[stream] == AV_CODEC_ID_NONE)
            return 0;
        bool covered = position < 0 || position >= first_after_seek[stream];
        if (!sink && covered)
            return 1;
        for (const auto &cue : cues)
        {
            if (cue.stream != stream || position < cue.start || position >= cue.end)
                continue;
            covered = true;
            if (!sink)
                break;
            sink(context, reinterpret_cast<const uint8_t *>(cue.text.data()), cue.text.size());
        }
        return covered ? 1 : 2;
    }
};
} // namespace rf
