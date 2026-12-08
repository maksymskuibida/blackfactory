use IO::Socket::UNIX; unlink $ARGV[0];
my $s = IO::Socket::UNIX->new(Local => $ARGV[0], Listen => 1) or exit 3;
my $c = IO::Socket::UNIX->new(Peer => $ARGV[0]) or exit 4;
my $a = $s->accept or exit 5; print $c "x\n"; $c->flush; my $l = <$a>; exit($l eq "x\n" ? 0 : 6);
