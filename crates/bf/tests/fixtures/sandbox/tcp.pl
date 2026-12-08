use IO::Socket::INET;
my $l = IO::Socket::INET->new(LocalAddr => "127.0.0.1", Listen => 1) or exit 7;
IO::Socket::INET->new(PeerAddr => "127.0.0.1:" . $l->sockport, Timeout => 3) or exit 8; exit 0;
