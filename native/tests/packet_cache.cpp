#include "../packet_cache.hpp"
#include <cassert>

int main()
{
    rf::PacketQueue queue;
    const auto append = [&queue](int stream, int64_t time, bool key) {
        auto packet = rf::packet();
        packet->stream_index = stream;
        packet->flags = key ? AV_PKT_FLAG_KEY : 0;
        rf::QueuedPacket entry{std::move(packet)};
        entry.time = time;
        queue.packets.push_back(std::move(entry));
    };

    constexpr int video = 2;
    constexpr int subtitle = 0;
    append(subtitle, 10, true);
    append(video, 12, true);
    append(video, 14, false);
    append(subtitle, 16, true);
    append(video, 20, true);
    append(subtitle, 22, true);

    assert(!queue.keyframe_at(video, 11, queue.packets.size()));
    assert(queue.keyframe_at(video, 18, queue.packets.size()) == 1);
    assert(queue.keyframe_at(video, 23, queue.packets.size()) == 4);
    assert(queue.keyframe_at(video, 23, 4) == 1);
}
