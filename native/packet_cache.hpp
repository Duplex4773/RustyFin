#pragma once
#include "media.hpp"

namespace rf
{
// Packet metadata and side data stay with libavformat. Large read-ahead queues
// move only the compressed payload to disk. A chunk disappears as soon as its
// last retained packet is discarded.
class PacketChunk
{
    HANDLE file = INVALID_HANDLE_VALUE;
    std::mutex mutex;
    DWORD size{};

    bool position(DWORD offset)
    {
        LARGE_INTEGER at{};
        at.QuadPart = offset;
        return SetFilePointerEx(file, at, nullptr, FILE_BEGIN);
    }

  public:
    bool open()
    {
        wchar_t folder[MAX_PATH + 1]{}, name[MAX_PATH + 1]{};
        const DWORD length = GetTempPathW(MAX_PATH, folder);
        if (!length || length >= MAX_PATH || !GetTempFileNameW(folder, L"rfn", 0, name))
            return false;
        file = CreateFileW(name, GENERIC_READ | GENERIC_WRITE | DELETE, FILE_SHARE_DELETE, nullptr,
                           OPEN_EXISTING, FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE, nullptr);
        if (file == INVALID_HANDLE_VALUE)
            DeleteFileW(name);
        return file != INVALID_HANDLE_VALUE;
    }
    ~PacketChunk()
    {
        if (file != INVALID_HANDLE_VALUE)
            CloseHandle(file);
    }
    bool full() const { return size >= 16u * 1024 * 1024; } // Single writer.
    bool append(const AVPacket &packet, DWORD &offset)
    {
        std::lock_guard lock(mutex);
        offset = size;
        DWORD written{};
        if (!position(size) || !WriteFile(file, packet.data, packet.size, &written, nullptr) ||
            written != static_cast<DWORD>(packet.size))
            return false;
        size += written;
        return true;
    }
    void restore(AVPacket &packet, DWORD offset)
    {
        packet.buf = av_buffer_alloc(static_cast<size_t>(packet.size) + AV_INPUT_BUFFER_PADDING_SIZE);
        if (!packet.buf)
            throw std::bad_alloc();
        packet.data = packet.buf->data;
        DWORD count{};
        std::lock_guard lock(mutex);
        if (!position(offset) || !ReadFile(file, packet.data, packet.size, &count, nullptr) ||
            count != static_cast<DWORD>(packet.size))
            winrt::throw_hresult(E_FAIL);
        memset(packet.data + packet.size, 0, AV_INPUT_BUFFER_PADDING_SIZE);
    }
};

struct QueuedPacket
{
    Packet packet;
    std::shared_ptr<PacketChunk> chunk{};
    DWORD offset{};
    int64_t time{AV_NOPTS_VALUE};
    size_t resident() const { return chunk ? 0 : packet->size; }
    bool spill(std::shared_ptr<PacketChunk> &writer)
    {
        if (!writer || writer->full())
        {
            auto next = std::make_shared<PacketChunk>();
            if (!next->open())
                return false;
            writer = std::move(next);
        }
        if (!writer->append(*packet, offset))
            return false;
        chunk = writer;
        av_buffer_unref(&packet->buf);
        packet->data = nullptr;
        return true;
    }
    Packet take()
    {
        if (chunk)
            chunk->restore(*packet, offset);
        return std::move(packet);
    }
    QueuedPacket copy() const
    {
        auto out = rf::packet();
        if (chunk)
        {
            // Disk-backed packets retain their properties without a RAM payload.
            avcheck(av_packet_copy_props(out.get(), packet.get()));
            out->size = packet->size;
        }
        else
        {
            avcheck(av_packet_ref(out.get(), packet.get()));
        }
        return {std::move(out), chunk, offset, time};
    }
};

struct PacketQueue
{
    std::deque<QueuedPacket> packets;
    size_t cursor{};

    bool empty() const { return cursor == packets.size(); }
    QueuedPacket read(bool retain, size_t &resident)
    {
        if (retain)
        {
            auto result = packets[cursor].copy();
            ++cursor;
            return result;
        }
        trim(cursor, resident);
        auto result = std::move(packets.front());
        resident -= result.resident();
        packets.pop_front();
        return result;
    }

    // The video queue also holds subtitle packets, which can be marked as
    // keyframes. Use only keyframes from the requested stream.
    std::optional<size_t> keyframe_at(int stream, int64_t time, size_t limit) const
    {
        std::optional<size_t> result;
        for (size_t i = 0; i < limit; ++i)
        {
            const auto &entry = packets[i];
            if (entry.packet->stream_index == stream && (entry.packet->flags & AV_PKT_FLAG_KEY) &&
                entry.time != AV_NOPTS_VALUE &&
                entry.time <= time && (!result || entry.time >= packets[*result].time))
                result = i;
        }
        return result;
    }

    // Audio packets are in timestamp order. Keep the packet that overlaps
    // the video keyframe, plus one packet of preroll where available.
    size_t audio_at(int64_t time, size_t limit) const
    {
        size_t i{};
        for (; i < limit; ++i)
        {
            const auto at = packets[i].time;
            if (at != AV_NOPTS_VALUE && at > time)
                break;
        }
        return i > 1 ? i - 2 : 0;
    }

    void trim(size_t count, size_t &resident)
    {
        for (size_t i = 0; i < count; ++i)
        {
            resident -= packets.front().resident();
            packets.pop_front();
        }
        cursor -= count;
    }
};
}
