FROM scratch
ARG BIN_SRC
COPY ${BIN_SRC} /zeroscale-agent
ENTRYPOINT ["/zeroscale-agent"]
