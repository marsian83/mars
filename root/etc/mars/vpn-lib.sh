# mars-vpn's root scripts (vpn-killswitch, vpn-lan) source this: what counts as local, and how
# a profile (/etc/wireguard/NAME.conf) is named and read.
lan4=(10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 169.254.0.0/16 224.0.0.0/4 255.255.255.255/32)
lan6=(fc00::/7 fe80::/10 ff00::/8)
profile_name='^[A-Za-z0-9_=+.-]{1,15}$'
fwmark_number='^(0x[0-9a-f]+|[0-9]+)$'

# config_values KEY FILE: every value of KEY in a profile, one per line, comma lists split
# (blanks inside a value stay: what reads the value decides what they mean)
config_values() {
  local key value
  while IFS='=' read -r key value || [ -n "$key" ]; do
    key=${key//[[:space:]]/} value=${value%%#*}
    [ "${key,,}" = "$1" ] || continue
    tr ',' '\n' <<<"$value" | sed 's/^[[:space:]]*//; s/[[:space:]]*$//; /^$/d'
  done <"$2"
}

# dns_servers NAME: the profile's DNS servers that are IP addresses, one per line, as vpn-helper
# parses and writes them (wg-quick also splits DNS at blanks, and so does vpn-helper; a search
# domain or anything else is dropped, so only a checked address reaches nft or ip).
dns_servers() {
  config_values dns "/etc/wireguard/$1.conf" | /usr/lib/mars/root/vpn-helper addresses
}
