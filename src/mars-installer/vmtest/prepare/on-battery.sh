hooks=/run/mars-install/test-hooks/power_supply
install -d -m 0755 "$hooks/AC" "$hooks/BAT0"
printf "Mains\n" >"$hooks/AC/type"
printf "0\n" >"$hooks/AC/online"
printf "Battery\n" >"$hooks/BAT0/type"
printf "Discharging\n" >"$hooks/BAT0/status"
printf "40\n" >"$hooks/BAT0/capacity"
