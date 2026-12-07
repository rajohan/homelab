#!/usr/bin/env python3
"""Small, certificate-verified DoH health check (RFC 8484 and RFC 1035).

Defaults test this machine, not the VIP: TLS dns.home.rajohan.no and
pve.home.rajohan.no A = 10.77.10.10. Success is silent; failure exits 1.
Only Python's standard library is required. No proxies or bootstrap DNS are used.
"""

import argparse
import http.client
import io
import ipaddress
import socket
import ssl
import struct
import sys
import time

DEFAULT_NAME = "pve.home.rajohan.no"
MAX_DNS = 65535
MAX_HTTP = 98304
NETWORK_BUDGET = 1.8


def encode_name(domain):
    labels = tuple(label.encode("idna").lower() for label in domain.rstrip(".").split("."))
    if any(not label or len(label) > 63 for label in labels):
        raise ValueError("invalid DNS name")
    wire = b"".join(bytes([len(label)]) + label for label in labels) + b"\0"
    if len(wire) > 255:
        raise ValueError("DNS name is too long")
    return labels, wire


def make_query(domain, qtype):
    labels, wire = encode_name(domain)
    # DoH correlates messages through HTTP; RFC 8484 recommends an ID of zero.
    return labels, struct.pack("!6H", 0, 0x0100, 1, 0, 0, 0) + wire + struct.pack("!HH", qtype, 1)


def parse_dns(packet, labels, qtype):
    """Return matching A/AAAA answers; reject malformed or unrelated replies."""
    def need(offset, size):
        if offset < 0 or offset + size > len(packet):
            raise ValueError("truncated DNS response")

    def name_at(start):
        offset, end, expanded = start, None, 1
        parts, seen = [], set()
        for _ in range(128):
            need(offset, 1)
            if offset in seen:
                raise ValueError("DNS compression loop")
            seen.add(offset)
            length = packet[offset]
            if length & 0xC0 == 0xC0:
                need(offset, 2)
                target = ((length & 0x3F) << 8) | packet[offset + 1]
                if target < 12 or target >= offset:
                    raise ValueError("invalid DNS compression pointer")
                end = offset + 2 if end is None else end
                offset = target
            elif length == 0:
                return tuple(parts), offset + 1 if end is None else end
            else:
                if length > 63:
                    raise ValueError("invalid DNS label type")
                need(offset + 1, length)
                expanded += length + 1
                if expanded > 255:
                    raise ValueError("expanded DNS name is too long")
                parts.append(packet[offset + 1:offset + 1 + length].lower())
                offset += length + 1
        raise ValueError("DNS compression exceeds parser limit")

    if not 12 <= len(packet) <= MAX_DNS:
        raise ValueError("invalid DNS message size")
    ident, flags, questions, answers, authority, additional = struct.unpack_from("!6H", packet)
    if ident != 0 or not flags & 0x8000 or flags & (0x7800 | 0x0200 | 0x0040) or questions != 1:
        raise ValueError("unexpected DNS response header")
    if flags & 0xF:
        raise ValueError("DNS server returned an error")
    question, offset = name_at(12)
    need(offset, 4)
    if question != labels or struct.unpack_from("!HH", packet, offset) != (qtype, 1):
        raise ValueError("DNS question mismatch")
    offset += 4
    records, aliases = [], {}
    for section, count in enumerate((answers, authority, additional)):
        for _ in range(count):
            owner, offset = name_at(offset)
            need(offset, 10)
            kind, rclass, ttl, size = struct.unpack_from("!HHIH", packet, offset)
            offset += 10
            need(offset, size)
            end = offset + size
            if kind == 41 and ttl >> 24:
                raise ValueError("DNS server returned an extended error")
            if rclass == 1 and kind in (1, 28):
                if size != (4 if kind == 1 else 16):
                    raise ValueError("invalid address record length")
                if section == 0 and kind == qtype:
                    records.append((owner, str(ipaddress.ip_address(packet[offset:end]))))
            elif rclass == 1 and kind == 5:
                target, consumed = name_at(offset)
                if consumed != end:
                    raise ValueError("invalid CNAME record length")
                if section == 0:
                    if owner in aliases and aliases[owner] != target:
                        raise ValueError("conflicting CNAME records")
                    aliases[owner] = target
            offset = end
    if offset != len(packet):
        raise ValueError("unexpected bytes after DNS records")
    reachable, current = set(), labels
    while current not in reachable:
        reachable.add(current)
        if current not in aliases:
            break
        current = aliases[current]
    else:
        raise ValueError("CNAME loop")
    result = {address for owner, address in records if owner in reachable}
    if not result:
        raise ValueError("no matching address answer")
    return result


def socket_target(address, port):
    host, separator, zone = address.partition("%")
    parsed = ipaddress.ip_address(host)
    if parsed.version == 4:
        if separator:
            raise ValueError("an IPv4 address cannot have an interface scope")
        return socket.AF_INET, (str(parsed), port)
    scope = int(zone) if zone.isdecimal() else socket.if_nametoindex(zone) if separator else 0
    return socket.AF_INET6, (str(parsed), port, 0, scope)


def parse_http(wire):
    # Parse the already bounded response with the standard-library HTTP parser.
    class MemorySocket:
        def makefile(self, *_args, **_kwargs):
            return io.BytesIO(wire)

    response = http.client.HTTPResponse(MemorySocket())
    response.begin()
    if response.status != 200:
        raise ValueError("DoH HTTP status is not 200")
    if response.getheader("Content-Type", "").split(";", 1)[0].strip().lower() != "application/dns-message":
        raise ValueError("unexpected DoH content type")
    length = response.length
    if length is not None and length > MAX_DNS:
        raise ValueError("DoH body is too large")
    body = response.read(MAX_DNS + 1)
    if len(body) > MAX_DNS or length is not None and len(body) != length:
        raise ValueError("invalid DoH body length")
    return body


def fetch_doh(address, port, server_name, query, cafile=None):
    deadline = time.monotonic() + NETWORK_BUDGET

    def remaining():
        seconds = deadline - time.monotonic()
        if seconds <= 0:
            raise TimeoutError("DoH network deadline exceeded")
        return min(1.0, seconds)

    # Reject HTTP header injection before connecting; SNI is independent of IP.
    host_labels, _ = encode_name(server_name)
    host = b".".join(host_labels).decode("ascii")
    if any(not (char.isalnum() or char in ".-") for char in host):
        raise ValueError("invalid TLS server name")
    family, target = socket_target(address, port)
    context = ssl.create_default_context(cafile=cafile)
    context.set_alpn_protocols(["http/1.1"])
    request = (
        "POST /dns-query HTTP/1.1\r\n"
        f"Host: {host}\r\nAccept: application/dns-message\r\n"
        "Content-Type: application/dns-message\r\n"
        f"Content-Length: {len(query)}\r\nConnection: close\r\n\r\n"
    ).encode("ascii") + query
    wire = bytearray()
    with socket.socket(family, socket.SOCK_STREAM) as raw:
        raw.settimeout(remaining())
        raw.connect(target)
        with context.wrap_socket(raw, server_hostname=host, do_handshake_on_connect=False) as secure:
            secure.settimeout(remaining())
            secure.do_handshake()
            secure.settimeout(remaining())
            secure.sendall(request)
            while True:
                secure.settimeout(remaining())
                chunk = secure.recv(min(4096, MAX_HTTP + 1 - len(wire)))
                if not chunk:
                    break
                wire.extend(chunk)
                if len(wire) > MAX_HTTP:
                    raise ValueError("DoH HTTP response is too large")
    return parse_http(bytes(wire))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--address", default="127.0.0.1", help="literal connection IP, including an IPv6 %%scope if needed")
    parser.add_argument("--port", type=int, default=443)
    parser.add_argument("--server-name", default="dns.home.rajohan.no", help="TLS SNI and certificate hostname")
    parser.add_argument("--domain", default=DEFAULT_NAME)
    parser.add_argument("--type", choices=("A", "AAAA"), default="A")
    parser.add_argument("--expect", help="required answer IP; default health check requires 10.77.10.10")
    parser.add_argument("--cafile", help="optional trusted CA file; certificate verification is never disabled")
    args = parser.parse_args(argv)
    try:
        if not 1 <= args.port <= 65535:
            raise ValueError("invalid TCP port")
        qtype = 1 if args.type == "A" else 28
        labels, query = make_query(args.domain, qtype)
        expected = args.expect
        if expected is None and labels == encode_name(DEFAULT_NAME)[0] and qtype == 1:
            expected = "10.77.10.10"
        if expected is not None:
            parsed = ipaddress.ip_address(expected)
            if parsed.version != (4 if qtype == 1 else 6):
                raise ValueError("expected address does not match the query type")
            expected = str(parsed)
        answers = parse_dns(fetch_doh(args.address, args.port, args.server_name, query, args.cafile), labels, qtype)
        if expected is not None and expected not in answers:
            raise ValueError("expected DNS address is absent")
        return 0
    except (OSError, ValueError, http.client.HTTPException) as error:
        print(f"AdGuard DoH check failed: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
