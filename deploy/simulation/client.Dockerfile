# The machine you deploy from and look at the app with.
FROM debian:trixie
RUN apt-get update -q \
    && apt-get install -y -q --no-install-recommends ca-certificates curl openssh-client python3 python3-bcrypt jq \
    && rm -rf /var/lib/apt/lists/*
CMD ["sleep", "infinity"]
